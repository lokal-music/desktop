//! True iTunes 7 3D Cover Flow view driven by `lokal_core::cover_flow`.
//! Matches Electron's `CoverFlow.jsx` interactions:
//! - Perspective-scaled depth-sorted cover stack with glossy floor reflections
//! - Click side cover to center, click centered cover to play
//! - Drag horizontally to scrub + velocity coasting, Left/Right arrows to step
//! - Flip info button to rotate sleeve back showing track info & PLAY pill
//! - Refresh button to shuffle fresh picks from the library

use crate::app::LokalApp;
use crate::theme::{ThemePalette, rgb_with_alpha};
use crate::widgets::{accent_color_for_index, artwork_box, bounds_tracker};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, StatefulInteractiveElement, Styled, div, px,
    rgba,
};
use lokal_core::cover_flow::{
    clamp_pos, flow_cover_geometry, flow_projected_corners, flow_responsive_spread,
    flow_visible_range,
};
use lokal_core::model::format_duration;

pub fn render_cover_flow(
    app: &mut LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let picks = app.cover_flow_picks.clone();
    if picks.is_empty() {
        return div()
            .p(px(28.0))
            .rounded(px(16.0))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child("Cover Flow is ready"),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(p.muted)
                    .child("Add music folders to browse your library in 3D Cover Flow."),
            )
            .into_any_element();
    }

    let count = picks.len();
    let pos = clamp_pos(app.cover_flow_pos, count);
    let active_idx = (pos.round() as usize).min(count - 1);
    let cover_size: f32 = 228.0;
    let stage_height: f32 = 340.0;
    let stage_width: f32 = app
        .cover_flow_bounds
        .get()
        .map(|b| f32::from(b.size.width).max(520.0))
        .unwrap_or(960.0);
    let spread = flow_responsive_spread(stage_width, cover_size, count, app.settings.performance_mode);
    let visible = flow_visible_range(active_idx, count);

    // Depth-sort back-to-front so center cover renders on top.
    let mut order: Vec<usize> = visible.collect();
    order.sort_by(|&a, &b| {
        let da = (a as f32 - pos).abs();
        let db = (b as f32 - pos).abs();
        db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
    });

    let center_x = stage_width * 0.5;
    let center_y: f32 = 138.0;

    let mut stage = div()
        .id("cover-flow-stage")
        .relative()
        .w_full()
        .h(px(stage_height))
        .rounded(px(18.0))
        .overflow_hidden()
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .cursor_grab()
        .child(bounds_tracker(app.cover_flow_bounds.clone()))
        // Subtle horizon floor sheen
        .child(
            div()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .h(px(96.0))
                .bg(rgba(0x00000038))
                .border_t_1()
                .border_color(rgba(0xffffff0e)),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.cover_flow_drag_last_x = Some(f32::from(ev.position.x));
                this.cover_flow_drag_total = 0.0;
                this.cover_flow_target = None;
                this.cover_flow_last_tick = Some(std::time::Instant::now());
            }),
        )
        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
            if let Some(last_x) = this.cover_flow_drag_last_x {
                if ev.pressed_button == Some(MouseButton::Left) {
                    let cur_x = f32::from(ev.position.x);
                    let dx = cur_x - last_x;
                    this.cover_flow_drag_last_x = Some(cur_x);
                    this.cover_flow_drag_total += dx.abs();
                    let n = this.cover_flow_picks.len();
                    this.cover_flow_pos = lokal_core::cover_flow::flow_drag(
                        this.cover_flow_pos,
                        dx,
                        160.0,
                        n,
                    );
                    this.cover_flow_velocity = (-dx / 160.0) * 18.0;
                    cx.notify();
                } else {
                    this.cover_flow_drag_last_x = None;
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if this.cover_flow_drag_last_x.take().is_some() {
                    let n = this.cover_flow_picks.len();
                    if n > 0 {
                        let plan = lokal_core::cover_flow::flow_coast_plan(
                            this.cover_flow_pos,
                            this.cover_flow_velocity,
                            n,
                        );
                        this.cover_flow_target = Some(plan.target as f32);
                        this.cover_flow_velocity = 0.0;
                        cx.notify();
                    }
                }
            }),
        )
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
            let n = this.cover_flow_picks.len();
            if n == 0 {
                return;
            }
            let delta = ev.delta.pixel_delta(px(1.0));
            let dx = f32::from(delta.x);
            let dy = f32::from(delta.y);
            let dominant = if dx.abs() > dy.abs() { dx } else { dy };
            let next = lokal_core::cover_flow::flow_wheel_target(
                this.cover_flow_pos,
                this.cover_flow_target,
                dominant * 0.65,
                110.0,
                n,
            );
            this.cover_flow_target = Some(next);
            this.cover_flow_flipped = false;
            cx.notify();
        }));

    for idx in order {
        let tidx = picks[idx];
        let Some(track) = app.library.tracks.get(tidx) else {
            continue;
        };
        let dist = idx as f32 - pos;
        let geom = flow_cover_geometry(dist, cover_size, app.settings.performance_mode, spread);
        if geom.opacity <= 0.01 {
            continue;
        }
        let quad = flow_projected_corners(dist, cover_size, app.settings.performance_mode, spread);
        let proj_w = (quad.top_right.x - quad.top_left.x).abs().max(24.0);
        let proj_h = ((quad.bottom_left.y - quad.top_left.y).abs()
            + (quad.bottom_right.y - quad.top_right.y).abs())
            * 0.5;
        let draw_h = proj_h.max(40.0).min(cover_size * 1.06);
        let draw_x = center_x + (quad.top_left.x + quad.top_right.x) * 0.5 - proj_w * 0.5;
        let draw_y = center_y - draw_h * 0.5 + (quad.top_left.y + quad.bottom_left.y) * 0.12;
        let is_center = idx == active_idx && dist.abs() < 0.35;
        let is_flipped = is_center && app.cover_flow_flipped;

        let tint = track
            .artwork_path
            .as_deref()
            .map(|path| app.artwork.dominant_color(path))
            .unwrap_or_else(|| accent_color_for_index(tidx));
        let art = track.artwork_path.clone();
        let title = track.title.clone();
        let artist = track.artist.clone();
        let album = track.album.clone();
        let dur = format_duration(track.duration_secs);
        let quality_label = track.quality_tier.label();

        // Ambient glow behind active centered cover
        if is_center && !app.settings.performance_mode {
            stage = stage.child(
                div()
                    .absolute()
                    .left(px(draw_x - 36.0))
                    .top(px(draw_y - 28.0))
                    .w(px(proj_w + 72.0))
                    .h(px(draw_h + 56.0))
                    .rounded(px(32.0))
                    .bg(rgb_with_alpha(tint, 0.20)),
            );
        }

        let card_content: AnyElement = if is_flipped {
            div()
                .w(px(proj_w))
                .h(px(draw_h))
                .p(px(16.0))
                .rounded(px(10.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.accent)
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent)
                                .child(quality_label),
                        )
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .truncate()
                                .child(title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.muted)
                                .truncate()
                                .child(artist.clone()),
                        )
                        .child(
                            div()
                                .mt(px(4.0))
                                .text_size(px(11.5))
                                .text_color(p.muted2)
                                .truncate()
                                .child(format!("{album} · {dur}")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .id("cf-flip-play")
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(999.0))
                                .bg(p.accent)
                                .text_size(px(11.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let list = this.cover_flow_picks.clone();
                                    this.play_list(list, idx, cx);
                                }))
                                .child("▶ PLAY"),
                        )
                        .child(
                            div()
                                .id("cf-flip-back")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(999.0))
                                .bg(p.surface3)
                                .text_size(px(11.0))
                                .text_color(p.text)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.cover_flow_flipped = false;
                                    cx.notify();
                                }))
                                .child("Flip"),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .relative()
                .w(px(proj_w))
                .h(px(draw_h))
                .rounded(px(8.0))
                .overflow_hidden()
                .border_1()
                .border_color(if is_center {
                    rgba(0xffffff44)
                } else {
                    rgba(0xffffff1a)
                })
                .child(artwork_box(art.as_deref(), draw_h.max(proj_w), 8.0, tint, p))
                .when(!is_center, |d| {
                    let dim = (dist.abs() * 0.14).clamp(0.12, 0.56);
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(gpui::Rgba {
                                r: 0.0,
                                g: 0.0,
                                b: 0.0,
                                a: dim,
                            }),
                    )
                })
                .into_any_element()
        };

        // Main cover card
        let cover_el = div()
            .id(("cf-item", idx))
            .absolute()
            .left(px(draw_x))
            .top(px(draw_y))
            .w(px(proj_w))
            .h(px(draw_h))
            .opacity(geom.opacity)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.cover_flow_drag_total > 6.0 {
                    this.cover_flow_drag_total = 0.0;
                    return;
                }
                if idx == active_idx && (this.cover_flow_pos - idx as f32).abs() < 0.35 {
                    let list = this.cover_flow_picks.clone();
                    this.play_list(list, idx, cx);
                } else {
                    this.cover_flow_target = Some(idx as f32);
                    this.cover_flow_flipped = false;
                    cx.notify();
                }
            }))
            .child(card_content);

        stage = stage.child(cover_el);

        // Subtle reflection bar below cover
        if geom.opacity > 0.2 {
            stage = stage.child(
                div()
                    .absolute()
                    .left(px(draw_x))
                    .top(px(draw_y + draw_h + 6.0))
                    .w(px(proj_w))
                    .h(px((draw_h * 0.20).min(42.0)))
                    .rounded(px(6.0))
                    .opacity(geom.opacity * 0.24)
                    .bg(rgb_with_alpha(tint, 0.38)),
            );
        }
    }

    // Floating Left / Right Arrows + Refresh + Flip controls
    let active_track = app.library.tracks.get(picks[active_idx]);
    let active_title = active_track.map(|t| t.title.clone()).unwrap_or_default();
    let active_artist = active_track.map(|t| t.artist.clone()).unwrap_or_default();
    let active_album = active_track.map(|t| t.album.clone()).unwrap_or_default();

    stage = stage
        .child(
            div()
                .id("cf-prev")
                .absolute()
                .left(px(14.0))
                .top(px(center_y - 18.0))
                .w(px(36.0))
                .h(px(36.0))
                .rounded_full()
                .bg(rgba(0x0a0a0acc))
                .border_1()
                .border_color(rgba(0xffffff22))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(15.0))
                .text_color(p.text)
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface3))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    let next = (this.cover_flow_pos.round() - 1.0).max(0.0);
                    this.cover_flow_target = Some(next);
                    this.cover_flow_flipped = false;
                    cx.notify();
                }))
                .child("‹"),
        )
        .child(
            div()
                .id("cf-next")
                .absolute()
                .right(px(14.0))
                .top(px(center_y - 18.0))
                .w(px(36.0))
                .h(px(36.0))
                .rounded_full()
                .bg(rgba(0x0a0a0acc))
                .border_1()
                .border_color(rgba(0xffffff22))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(15.0))
                .text_color(p.text)
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface3))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    let max_i = this.cover_flow_picks.len().saturating_sub(1) as f32;
                    let next = (this.cover_flow_pos.round() + 1.0).min(max_i);
                    this.cover_flow_target = Some(next);
                    this.cover_flow_flipped = false;
                    cx.notify();
                }))
                .child("›"),
        )
        // Top-right Flip & Shuffle picks buttons
        .child(
            div()
                .absolute()
                .top(px(12.0))
                .right(px(12.0))
                .flex()
                .flex_row()
                .gap(px(6.0))
                .child(
                    div()
                        .id("cf-info-flip")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded_full()
                        .bg(if app.cover_flow_flipped {
                            p.accent
                        } else {
                            rgba(0x0a0a0acc)
                        })
                        .border_1()
                        .border_color(rgba(0xffffff22))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if app.cover_flow_flipped {
                            p.accent_fg
                        } else {
                            p.text
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.cover_flow_flipped = !this.cover_flow_flipped;
                            cx.notify();
                        }))
                        .child("ⓘ Details"),
                )
                .child(
                    div()
                        .id("cf-refresh-picks")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded_full()
                        .bg(rgba(0x0a0a0acc))
                        .border_1()
                        .border_color(rgba(0xffffff22))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.refresh_cover_flow_picks();
                            cx.notify();
                        }))
                        .child("↻ Shuffle"),
                ),
        )
        // Bottom centered caption matching Electron Cover Flow
        .child(
            div()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(14.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .truncate()
                        .child(active_title),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .truncate()
                        .child(format!("{active_artist} · {active_album}")),
                )
                .child(
                    div()
                        .mt(px(2.0))
                        .text_size(px(10.5))
                        .text_color(p.muted2)
                        .child(format!("{} / {} · click center to play · drag or scroll to spin", active_idx + 1, count)),
                ),
        );

    stage.into_any_element()
}
