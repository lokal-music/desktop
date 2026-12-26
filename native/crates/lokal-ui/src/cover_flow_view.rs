//! True iTunes 7 3D Perspective Cover Flow (1:1 Electron `CoverFlow.jsx`).
//!
//! Renders angled side sleeves using exact perspective-correct inverse homography
//! (`flow_projected_corners` from `lokal_core::cover_flow`) into cached BGRA
//! `gpui::RenderImage` textures, floating directly on the page background with
//! zero box/border clutter.

use crate::app::LokalApp;
use crate::theme::ThemePalette;
use crate::widgets::{accent_color_for_index, artwork_box, bounds_tracker, cached_file_exists};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, RenderImage, StatefulInteractiveElement, Styled, div, img, px,
    rgba,
};
use image::{Frame, RgbaImage};
use lokal_core::cover_flow::{
    clamp_pos, flow_projected_corners, flow_responsive_spread, flow_visible_range,
};
use lokal_core::model::RgbColor;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const SRC_DIM: u32 = 240;
const MAX_SRC_CACHE: usize = 128;
const MAX_WARP_CACHE: usize = 180;

#[derive(Hash, PartialEq, Eq, Clone)]
struct WarpKey {
    art_key: String,
    dist_q: i32,
    size_q: i32,
    spread_q: i32,
}

static SRC_ART_CACHE: OnceLock<Mutex<HashMap<String, Arc<RgbaImage>>>> = OnceLock::new();
static WARP_IMG_CACHE: OnceLock<Mutex<HashMap<WarpKey, (Arc<RenderImage>, f32, f32, f32, f32)>>> =
    OnceLock::new();

fn procedural_vinyl_rgba(tint: RgbColor, size: u32) -> RgbaImage {
    let mut img = RgbaImage::new(size, size);
    let half = size as f32 * 0.5;
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 / size as f32;
            let fy = y as f32 / size as f32;
            let mix = ((fx * 0.6 + fy * 0.4) * 0.7).clamp(0.0, 1.0);
            let mut r = (tint.r as f32 * (0.55 - mix * 0.35) + 18.0).clamp(0.0, 255.0);
            let mut g = (tint.g as f32 * (0.55 - mix * 0.35) + 18.0).clamp(0.0, 255.0);
            let mut b = (tint.b as f32 * (0.55 - mix * 0.35) + 22.0).clamp(0.0, 255.0);

            let dx = x as f32 - half;
            let dy = y as f32 - half;
            let d = (dx * dx + dy * dy).sqrt() / half;
            if (d - 0.44).abs() < 0.015 {
                r = (r + 58.0).min(255.0);
                g = (g + 58.0).min(255.0);
                b = (b + 58.0).min(255.0);
            } else if d < 0.14 {
                r = tint.r as f32 * 0.92;
                g = tint.g as f32 * 0.92;
                b = tint.b as f32 * 0.92;
            } else if d < 0.42 {
                r *= 0.62;
                g *= 0.62;
                b *= 0.62;
            }
            img.put_pixel(x, y, image::Rgba([r as u8, g as u8, b as u8, 255]));
        }
    }
    img
}

fn load_source_rgba(art_path: Option<&str>, tint: RgbColor) -> (String, Arc<RgbaImage>) {
    let key = match art_path {
        Some(path) if !path.is_empty() && cached_file_exists(path) => path.to_string(),
        _ => format!("__vinyl_{:02x}{:02x}{:02x}", tint.r, tint.g, tint.b),
    };
    let cache = SRC_ART_CACHE.get_or_init(|| Mutex::new(HashMap::with_capacity(64)));
    if let Some(hit) = cache.lock().get(&key).cloned() {
        return (key, hit);
    }

    let rgba = if let Some(path) = art_path.filter(|p| !p.is_empty() && cached_file_exists(p)) {
        image::open(path)
            .map(|decoded| {
                let thumb = decoded.resize_to_fill(
                    SRC_DIM,
                    SRC_DIM,
                    image::imageops::FilterType::Triangle,
                );
                thumb.to_rgba8()
            })
            .unwrap_or_else(|_| procedural_vinyl_rgba(tint, SRC_DIM))
    } else {
        procedural_vinyl_rgba(tint, SRC_DIM)
    };
    let arc = Arc::new(rgba);
    let mut guard = cache.lock();
    if guard.len() >= MAX_SRC_CACHE {
        guard.clear();
    }
    guard.insert(key.clone(), Arc::clone(&arc));
    (key, arc)
}

/// Exact perspective-correct inverse trapezoid warp for a Y-axis-rotated square cover.
/// Returns `(bgra_image, min_x, min_y, width, height)` in center-relative pixel coordinates.
fn warp_cover_quad(
    src: &RgbaImage,
    dist: f32,
    cover_size: f32,
    spread: f32,
) -> Option<(RgbaImage, f32, f32, f32, f32)> {
    let quad = flow_projected_corners(dist, cover_size, false, spread);
    let (tl, tr, bl, br) = if quad.top_left.x <= quad.top_right.x {
        (quad.top_left, quad.top_right, quad.bottom_left, quad.bottom_right)
    } else {
        (quad.top_right, quad.top_left, quad.bottom_right, quad.bottom_left)
    };

    let x_l = tl.x;
    let x_r = tr.x;
    let span_x = x_r - x_l;
    if span_x < 4.0 {
        return None;
    }

    let min_x = x_l.floor() - 1.0;
    let max_x = x_r.ceil() + 1.0;
    let min_y = tl.y.min(tr.y).floor() - 1.0;
    let max_y = bl.y.max(br.y).ceil() + 1.0;
    let out_w = (max_x - min_x).ceil().clamp(4.0, 640.0) as u32;
    let out_h = (max_y - min_y).ceil().clamp(4.0, 640.0) as u32;

    let s_l = tl.scale.max(0.05);
    let s_r = tr.scale.max(0.05);
    let sw = (src.width() - 1) as f32;
    let sh = (src.height() - 1) as f32;
    let src_raw = src.as_raw();
    let src_w = src.width() as usize;

    let abs_d = dist.abs();
    let base_dim = (abs_d.min(1.0) * 0.16 + (abs_d - 1.0).max(0.0) * 0.08).clamp(0.0, 0.50);
    let fade_alpha = (5.0 - abs_d).clamp(0.0, 1.0);
    let radius = (4.0 * ((tl.scale + tr.scale) * 0.5)).clamp(1.5, 6.0);

    let mut out = RgbaImage::new(out_w, out_h);
    let dst = out.as_mut();

    for dx in 0..out_w {
        let wx = min_x + dx as f32 + 0.5;
        let edge_x = ((wx - x_l + 0.75) / 1.5).clamp(0.0, 1.0)
            * ((x_r - wx + 0.75) / 1.5).clamp(0.0, 1.0);
        if edge_x <= 0.0 {
            continue;
        }
        let alpha = ((wx - x_l) / span_x).clamp(0.0, 1.0);
        let y_top = tl.y + (tr.y - tl.y) * alpha;
        let y_bot = bl.y + (br.y - bl.y) * alpha;
        let span_y = (y_bot - y_top).max(1.0);

        let denom = (1.0 - alpha) * s_l + alpha * s_r;
        let u = if denom > 1e-4 {
            ((alpha * s_r) / denom).clamp(0.0, 1.0)
        } else {
            alpha
        };

        // Subtle directional shading: darken the receding inner edge for tactile 3D depth.
        let recede_t = if dist < 0.0 { u } else { 1.0 - u };
        let shade = (1.0 - base_dim - recede_t * abs_d.min(1.0) * 0.24).clamp(0.32, 1.0);

        let sx = u * sw;
        let sx0 = sx.floor() as usize;
        let sx1 = (sx0 + 1).min(src_w - 1);
        let fx = sx - sx0 as f32;
        let one_fx = 1.0 - fx;

        let px_left = u * cover_size;
        let px_right = (1.0 - u) * cover_size;
        let near_edge_x = px_left.min(px_right);

        for dy in 0..out_h {
            let wy = min_y + dy as f32 + 0.5;
            let edge_y = ((wy - y_top + 0.75) / 1.5).clamp(0.0, 1.0)
                * ((y_bot - wy + 0.75) / 1.5).clamp(0.0, 1.0);
            if edge_y <= 0.0 {
                continue;
            }
            let v = ((wy - y_top) / span_y).clamp(0.0, 1.0);

            // Soft corner rounding in texture space
            let py_top = v * cover_size;
            let py_bot = (1.0 - v) * cover_size;
            let near_edge_y = py_top.min(py_bot);
            let mut corner_aa = 1.0f32;
            if near_edge_x < radius && near_edge_y < radius {
                let cdx = radius - near_edge_x;
                let cdy = radius - near_edge_y;
                let dist_c = (cdx * cdx + cdy * cdy).sqrt();
                corner_aa = (radius + 0.75 - dist_c).clamp(0.0, 1.0);
                if corner_aa <= 0.0 {
                    continue;
                }
            }

            let sy = v * sh;
            let sy0 = sy.floor() as usize;
            let sy1 = (sy0 + 1).min(src.height() as usize - 1);
            let fy = sy - sy0 as f32;
            let one_fy = 1.0 - fy;

            let i00 = (sy0 * src_w + sx0) * 4;
            let i10 = (sy0 * src_w + sx1) * 4;
            let i01 = (sy1 * src_w + sx0) * 4;
            let i11 = (sy1 * src_w + sx1) * 4;

            let w00 = one_fx * one_fy;
            let w10 = fx * one_fy;
            let w01 = one_fx * fy;
            let w11 = fx * fy;

            let r = (src_raw[i00] as f32 * w00
                + src_raw[i10] as f32 * w10
                + src_raw[i01] as f32 * w01
                + src_raw[i11] as f32 * w11)
                * shade;
            let g = (src_raw[i00 + 1] as f32 * w00
                + src_raw[i10 + 1] as f32 * w10
                + src_raw[i01 + 1] as f32 * w01
                + src_raw[i11 + 1] as f32 * w11)
                * shade;
            let b = (src_raw[i00 + 2] as f32 * w00
                + src_raw[i10 + 2] as f32 * w10
                + src_raw[i01 + 2] as f32 * w01
                + src_raw[i11 + 2] as f32 * w11)
                * shade;
            let a = (edge_x * edge_y * corner_aa * fade_alpha * 255.0).clamp(0.0, 255.0);

            // GPUI RenderImage expects BGRA byte order!
            let off = ((dy * out_w + dx) * 4) as usize;
            dst[off] = b.clamp(0.0, 255.0) as u8;
            dst[off + 1] = g.clamp(0.0, 255.0) as u8;
            dst[off + 2] = r.clamp(0.0, 255.0) as u8;
            dst[off + 3] = a as u8;
        }
    }

    Some((out, min_x, min_y, out_w as f32, out_h as f32))
}

fn get_warped_render_image(
    art_path: Option<&str>,
    tint: RgbColor,
    dist: f32,
    cover_size: f32,
    spread: f32,
) -> Option<(Arc<RenderImage>, f32, f32, f32, f32)> {
    let (art_key, src) = load_source_rgba(art_path, tint);
    let key = WarpKey {
        art_key,
        dist_q: (dist * 24.0).round() as i32,
        size_q: (cover_size * 0.5).round() as i32,
        spread_q: (spread * 10.0).round() as i32,
    };
    let cache = WARP_IMG_CACHE.get_or_init(|| Mutex::new(HashMap::with_capacity(128)));
    if let Some(hit) = cache.lock().get(&key).cloned() {
        return Some(hit);
    }
    let q_dist = key.dist_q as f32 / 24.0;
    let q_size = (key.size_q as f32 * 2.0).max(120.0);
    let q_spread = key.spread_q as f32 / 10.0;
    let (bgra, min_x, min_y, w, h) = warp_cover_quad(&src, q_dist, q_size, q_spread)?;
    let render_img = Arc::new(RenderImage::new(vec![Frame::new(bgra)]));
    let entry = (render_img, min_x, min_y, w, h);
    let mut guard = cache.lock();
    if guard.len() >= MAX_WARP_CACHE {
        guard.clear();
    }
    guard.insert(key, entry.clone());
    Some(entry)
}

pub fn render_cover_flow(
    app: &mut LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    if app.cover_flow_picks.len() <= 1 && app.library.tracks.len() > 1 {
        app.refresh_cover_flow_picks();
    }
    let picks = app.cover_flow_picks.clone();
    if picks.is_empty() {
        return div().into_any_element();
    }

    let count = picks.len();
    let pos = clamp_pos(app.cover_flow_pos, count);
    let active_idx = (pos.round() as usize).min(count - 1);
    let stage_width: f32 = app
        .cover_flow_bounds
        .get()
        .map(|b| f32::from(b.size.width).max(520.0))
        .unwrap_or(1040.0);
    let cover_size: f32 = (stage_width * 0.28).clamp(220.0, 296.0);
    let stage_height: f32 = cover_size + 52.0;
    let spread = flow_responsive_spread(stage_width, cover_size, count, app.settings.performance_mode);
    let visible = flow_visible_range(active_idx, count);

    // Depth-sort back-to-front so center cover paints cleanly on top.
    let mut order: Vec<usize> = visible.collect();
    order.sort_by(|&a, &b| {
        let da = (a as f32 - pos).abs();
        let db = (b as f32 - pos).abs();
        db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
    });

    let center_x = stage_width * 0.5;
    let center_y = stage_height * 0.48;

    let mut stage = div()
        .id("cover-flow-stage")
        .relative()
        .w_full()
        .h(px(stage_height))
        .overflow_hidden()
        .cursor_grab()
        .child(bounds_tracker(app.cover_flow_bounds.clone()))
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
                        180.0,
                        n,
                    );
                    this.cover_flow_velocity = (-dx / 180.0) * 18.0;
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
        if dist.abs() >= 4.95 {
            continue;
        }
        let tint = track
            .artwork_path
            .as_deref()
            .map(|path| app.artwork.dominant_color(path))
            .unwrap_or_else(|| accent_color_for_index(tidx));
        let art = track.artwork_path.clone();

        if dist.abs() < 0.04 {
            // Crisp unwarped centered artwork with clean subtle drop shadow
            let left = center_x - cover_size * 0.5;
            let top = center_y - cover_size * 0.5;
            stage = stage
                .child(
                    div()
                        .absolute()
                        .left(px(left + 4.0))
                        .top(px(top + 14.0))
                        .w(px(cover_size - 8.0))
                        .h(px(cover_size - 4.0))
                        .rounded(px(8.0))
                        .bg(rgba(0x0000007a)),
                )
                .child(
                    div()
                        .id(("cf-item", idx))
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(cover_size))
                        .h(px(cover_size))
                        .rounded(px(6.0))
                        .overflow_hidden()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.cover_flow_drag_total > 6.0 {
                                this.cover_flow_drag_total = 0.0;
                                return;
                            }
                            let list = this.cover_flow_picks.clone();
                            this.play_list(list, idx, cx);
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.context_menu = Some(crate::app::TrackContextMenu {
                                    track_idx: tidx,
                                    row_pos: None,
                                    x: f32::from(ev.position.x),
                                    y: f32::from(ev.position.y),
                                    confirm_delete: false,
                                });
                                cx.notify();
                            }),
                        )
                        .child(artwork_box(art.as_deref(), cover_size, 6.0, tint, p)),
                );
        } else if let Some((warped, min_x, min_y, w, h)) =
            get_warped_render_image(art.as_deref(), tint, dist, cover_size, spread)
        {
            let left = center_x + min_x;
            let top = center_y + min_y;
            stage = stage.child(
                div()
                    .id(("cf-item", idx))
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(w))
                    .h(px(h))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.cover_flow_drag_total > 6.0 {
                            this.cover_flow_drag_total = 0.0;
                            return;
                        }
                        this.cover_flow_target = Some(idx as f32);
                        this.cover_flow_flipped = false;
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.context_menu = Some(crate::app::TrackContextMenu {
                                track_idx: tidx,
                                row_pos: None,
                                x: f32::from(ev.position.x),
                                y: f32::from(ev.position.y),
                                confirm_delete: false,
                            });
                            cx.notify();
                        }),
                    )
                    .child(img(warped).w(px(w)).h(px(h))),
            );
        }
    }

    let active_track = app.library.tracks.get(picks[active_idx]);
    let active_title = active_track.map(|t| t.title.clone()).unwrap_or_default();
    let active_artist = active_track.map(|t| t.artist.clone()).unwrap_or_default();

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.0))
        .child(stage)
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.0))
                .px(px(24.0))
                .child(
                    div()
                        .text_size(px(17.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .truncate()
                        .child(active_title),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(p.muted)
                        .truncate()
                        .child(active_artist),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perspective_warp_produces_tapered_bgra_trapezoid() {
        let src = procedural_vinyl_rgba(RgbColor { r: 232, g: 255, b: 87 }, SRC_DIM);
        let (warped, min_x, _min_y, w, h) =
            warp_cover_quad(&src, 1.0, 260.0, 1.0).expect("warp should succeed");
        assert!(w > 20.0 && h > 100.0);
        assert!(min_x > 0.0, "right neighbor should sit to the right of center");
        // Top-right corner of the axis-aligned bounding box is outside the sloped trapezoid -> transparent.
        assert_eq!(warped.get_pixel(warped.width() - 1, 0)[3], 0);
        // Center pixel of warped image must be opaque.
        assert_eq!(warped.get_pixel(warped.width() / 2, warped.height() / 2)[3], 255);
    }
}
