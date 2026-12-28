//! Home → Flow endless mood mix UI (1:1 port of `src/components/FlowPanel.jsx`).

use crate::app::LokalApp;
use crate::theme::{ThemePalette, flow_orb_gradient};
use crate::widgets::{accent_color_for_index, artwork_box, pill_button};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgba,
};
use lokal_core::flow::{FlowMood, top_flow_genres};
use lokal_core::model::format_duration;

pub fn render_flow_tab(
    app: &mut LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let active_mood = app.flow_mood();
    let main_w: f32 = app.main_content_bounds.get().map(|b| f32::from(b.size.width)).unwrap_or(920.0);
    let lm = crate::design_tokens::LayoutMetrics::for_width(main_w);
    let tuner = app.settings.flow_tuner.clone();
    let pulse = 1.0 + (app.anim_clock * 2.2).sin() * 0.08;
    let suggested = top_flow_genres(&app.library.tracks, 10);

    let mut mood_row = div().flex().flex_row().flex_wrap().gap(px(8.0));
    for (idx, mood) in FlowMood::ALL.into_iter().enumerate() {
        let selected = mood == active_mood;
        mood_row = mood_row.child(
            div()
                .id(("flow-mood", idx))
                .px(px(16.0))
                .py(px(8.0))
                .rounded_full()
                .bg(if selected { p.accent } else { p.surface })
                .border_1()
                .border_color(if selected { p.accent } else { p.border })
                .cursor_pointer()
                .hover(move |s| {
                    if selected {
                        s
                    } else {
                        s.bg(p.surface2).border_color(p.border2)
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_flow_mood(mood, cx);
                }))
                .text_size(px(13.0))
                .font_weight(if selected {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if selected { p.accent_fg } else { p.text })
                .child(mood.label()),
        );
    }

    let mut genre_chips = div().flex().flex_row().flex_wrap().gap(px(8.0));
    for (idx, genre) in suggested.iter().enumerate() {
        let key = genre.clone();
        let state = tuner.genres.get(&key).copied();
        let label = match state {
            Some(true) => format!("+ {}", title_case(genre)),
            Some(false) => format!("✕ {}", title_case(genre)),
            None => title_case(genre),
        };
        let bg = match state {
            Some(true) => p.accent_dim,
            Some(false) => p.surface,
            None => p.surface2,
        };
        let border = match state {
            Some(true) => p.accent,
            Some(false) => p.border,
            None => p.border,
        };
        let fg = match state {
            Some(true) => p.accent,
            Some(false) => p.muted2,
            None => p.text,
        };
        genre_chips = genre_chips.child(
            div()
                .id(("flow-genre", idx))
                .px(px(12.0))
                .py(px(4.0))
                .rounded_full()
                .bg(bg)
                .border_1()
                .border_color(border)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.cycle_flow_genre(&key, cx);
                }))
                .child(label),
        );
    }

    let adv_pct = (tuner.adventurous.clamp(0.0, 1.0) * 100.0).round() as i32;
    let rec_pct = (tuner.recent.clamp(0.0, 1.0) * 100.0).round() as i32;

    let mut preview_col = div().flex().flex_col().gap(px(8.0));
    let preview = app.flow_preview_indices.clone();
    if preview.is_empty() {
        preview_col = preview_col.child(
            div()
                .p(px(16.0))
                .rounded(px(12.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .text_size(px(13.0))
                .text_color(p.muted)
                .child("No matching songs for this mood and genre filter yet."),
        );
    } else {
        for (pos, &tidx) in preview.iter().take(6).enumerate() {
            let Some(t) = app.library.tracks.get(tidx) else {
                continue;
            };
            let title = t.title.clone();
            let artist = t.artist.clone();
            let dur = format_duration(t.duration_secs);
            let art = t.artwork_path.clone();
            let tint = accent_color_for_index(tidx);
            let list = preview.clone();
            preview_col = preview_col.child(
                div()
                    .id(("flow-prev", pos))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .border_b_1()
                    .border_color(rgba(0xffffff08))
                    .hover(|s| s.bg(rgba(0xffffff0a)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.flow_active = true;
                        this.play_list(list.clone(), pos, cx);
                    }))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(artwork_box(art.as_deref(), 38.0, 6.0, tint, p))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text)
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(artist),
                            ),
                    )
                    .child(div().text_size(px(12.0)).text_color(p.muted).child(dur)),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        // Hero banner with subtle ambient gradient (de-carded Electron FlowPanel)
        .child(
            div()
                .p(px(24.0))
                .rounded(px(16.0))
                .bg(gpui::linear_gradient(
                    125.0,
                    gpui::linear_color_stop(rgba(0xffffff0c), 0.0),
                    gpui::linear_color_stop(rgba(0x18182299), 1.0),
                ))
                .border_1()
                .border_color(rgba(0xffffff14))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(24.0))
                .child(
                    div()
                        .w(px(92.0))
                        .h(px(92.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .w(px(68.0 * pulse))
                                .h(px(68.0 * pulse))
                                .rounded_full()
                                .bg(flow_orb_gradient(p.accent))
                                .border_1()
                                .border_color(rgba(0xffffff55))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(24.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(0xffffffff))
                                .child("∞"),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.muted)
                                .child("FLOW"),
                        )
                        .child(
                            div()
                                .text_size(px(32.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child(format!("{} ∞", active_mood.label())),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child(format!(
                                    "Your personal soundtrack · {} tracks ready",
                                    app.flow_preview_indices.len()
                                )),
                        )
                        .child(
                            div()
                                .mt(px(8.0))
                                .flex()
                                .flex_row()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("flow-play-btn")
                                        .px(px(16.0))
                                        .py(px(8.0))
                                        .rounded_full()
                                        .bg(gpui::rgb(0xffffff))
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(gpui::rgb(0x0a0a0a))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.start_flow_session(cx);
                                        }))
                                        .child(if app.flow_active {
                                            "▶ Retune & Play Flow"
                                        } else {
                                            "▶ Play Flow"
                                        }),
                                )
                                .child(
                                    pill_button("Save as Playlist", false, p)
                                        .id("flow-save-pl")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.save_flow_as_playlist(cx);
                                        })),
                                )
                                .child(
                                    pill_button("↻ Reshuffle", false, p)
                                        .id("flow-reshuffle")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.recompute_flow_preview();
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        )
        // Mood selector grid
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted2)
                        .child("CHOOSE A MOOD"),
                )
                .child(mood_row),
        )
        // Flow Tuner (2-column subtle panels matching Electron FlowPanel.jsx)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted2)
                        .child("FLOW TUNER"),
                )
                .child(
                    div()
                        .flex()
                        .when(lm.two_col_dashboard, |d| d.flex_row())
                        .when(!lm.two_col_dashboard, |d| d.flex_col())
                        .gap(px(lm.gutter))
                        .child(
                            div()
                                .flex_1()
                                .p(px(16.0))
                                .rounded(px(16.0))
                                .bg(rgba(0xffffff06))
                                .border_1()
                                .border_color(rgba(0xffffff10))
                                .flex()
                                .flex_col()
                                .gap(px(16.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .justify_between()
                                                .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(p.text).child("Discovery"))
                                                .child(div().text_size(px(11.0)).text_color(p.muted).child(format!("{adv_pct}% fresh finds"))),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .h(px(4.0))
                                                .rounded_full()
                                                .bg(rgba(0xffffff18))
                                                .relative()
                                                .flex()
                                                .items_center()
                                                .child(div().h_full().w(gpui::relative((adv_pct as f32 / 100.0).clamp(0.03, 1.0))).rounded_full().bg(p.accent))
                                                .child(div().w(px(10.0)).h(px(10.0)).ml(px(-4.0)).rounded_full().bg(gpui::rgb(0xffffff))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(8.0))
                                                .child(pill_button("Favourites", adv_pct <= 20, p).id("adv-0").on_click(cx.listener(|this, _, _, cx| {
                                                    this.settings.flow_tuner.adventurous = 0.05;
                                                    this.recompute_flow_preview();
                                                    this.save_settings();
                                                    cx.notify();
                                                })))
                                                .child(pill_button("Balanced", (21..=55).contains(&adv_pct), p).id("adv-1").on_click(cx.listener(|this, _, _, cx| {
                                                    this.settings.flow_tuner.adventurous = 0.35;
                                                    this.recompute_flow_preview();
                                                    this.save_settings();
                                                    cx.notify();
                                                })))
                                                .child(pill_button("Adventurous", adv_pct > 55, p).id("adv-2").on_click(cx.listener(|this, _, _, cx| {
                                                    this.settings.flow_tuner.adventurous = 0.85;
                                                    this.recompute_flow_preview();
                                                    this.save_settings();
                                                    cx.notify();
                                                }))),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .justify_between()
                                                .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(p.text).child("Era"))
                                                .child(div().text_size(px(11.0)).text_color(p.muted).child(format!("{rec_pct}% lately"))),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .h(px(4.0))
                                                .rounded_full()
                                                .bg(rgba(0xffffff18))
                                                .relative()
                                                .flex()
                                                .items_center()
                                                .child(div().h_full().w(gpui::relative((rec_pct as f32 / 100.0).clamp(0.03, 1.0))).rounded_full().bg(p.accent))
                                                .child(div().w(px(10.0)).h(px(10.0)).ml(px(-4.0)).rounded_full().bg(gpui::rgb(0xffffff))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(8.0))
                                                .child(pill_button("All-Time", rec_pct <= 25, p).id("rec-0").on_click(cx.listener(|this, _, _, cx| {
                                                    this.settings.flow_tuner.recent = 0.1;
                                                    this.recompute_flow_preview();
                                                    this.save_settings();
                                                    cx.notify();
                                                })))
                                                .child(pill_button("Mixed", (26..=65).contains(&rec_pct), p).id("rec-1").on_click(cx.listener(|this, _, _, cx| {
                                                    this.settings.flow_tuner.recent = 0.45;
                                                    this.recompute_flow_preview();
                                                    this.save_settings();
                                                    cx.notify();
                                                })))
                                                .child(pill_button("Lately", rec_pct > 65, p).id("rec-2").on_click(cx.listener(|this, _, _, cx| {
                                                    this.settings.flow_tuner.recent = 0.9;
                                                    this.recompute_flow_preview();
                                                    this.save_settings();
                                                    cx.notify();
                                                }))),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .p(px(16.0))
                                .rounded(px(16.0))
                                .bg(rgba(0xffffff06))
                                .border_1()
                                .border_color(rgba(0xffffff10))
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.text)
                                        .child("Genres"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.muted)
                                        .child("Click to boost → exclude → neutral"),
                                )
                                .child(genre_chips),
                        ),
                ),
        )
        // Upcoming preview list
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted2)
                        .child("UPCOMING IN THIS FLOW"),
                )
                .child(preview_col),
        )
        .into_any_element()
}

fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cap = true;
    for ch in s.chars() {
        if ch.is_whitespace() || ch == '-' || ch == '/' {
            cap = true;
            out.push(ch);
        } else if cap {
            out.extend(ch.to_uppercase());
            cap = false;
        } else {
            out.push(ch);
        }
    }
    out
}
