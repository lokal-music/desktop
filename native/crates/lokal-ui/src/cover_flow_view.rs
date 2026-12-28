//! True GPU Zero-Upload 120Hz VSYNC 3D Perspective Cover Flow (1:1 Electron `CoverFlow.jsx`).
//!
//! Architecture:
//! - Background worker threads decode each cover ONCE into a crisp `320×320` BGRA `RenderImage`.
//! - ZERO CPU pixel warping. ZERO per-frame texture uploads. ZERO quantized angle steps.
//! - Uses GPUI's native `window.paint_image(strip_bounds, virtual_img_bounds, ...)` sub-tile
//!   projection inside a single `gpui::canvas`, mapping exact perspective-correct `u(alpha)`
//!   coordinates directly on the GPU for every fractional angle.
//! - Drives animation via `window.request_animation_frame()` at native monitor VSYNC (60/120/144Hz),
//!   NOT `background_executor().timer(16ms)` (which rounds to ~31ms / 32 FPS on Windows).

use crate::app::LokalApp;
use crate::theme::ThemePalette;
use crate::widgets::{accent_color_for_index, bounds_tracker, cached_file_exists};
use gpui::{
    AnyElement, Bounds, Context, Corners, FontWeight, Hsla, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, Pixels, RenderImage, Rgba, Size,
    StatefulInteractiveElement, Styled, Window, canvas, div, fill, point, px, rgba,
};
use image::{Frame, RgbaImage};
use lokal_core::cover_flow::{
    VelocitySample, clamp_pos, flow_index_at, flow_pixels_per_cover, flow_projected_corners,
    flow_responsive_spread, flow_visible_range, flow_wheel_ease, flow_wheel_target,
};
use lokal_core::model::RgbColor;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const COVER_TEX_DIM: u32 = 640;
const MAX_TEX_CACHE: usize = 64;

struct CoverTextureCache {
    textures: HashMap<String, Arc<RenderImage>>,
    order: Vec<String>,
    in_flight: HashSet<String>,
    pending_drops: Vec<Arc<RenderImage>>,
}

static TEX_CACHE: OnceLock<Mutex<CoverTextureCache>> = OnceLock::new();
static READY_REV: AtomicU64 = AtomicU64::new(0);
static QA_PERF_ENABLED: OnceLock<bool> = OnceLock::new();

fn qa_perf_enabled() -> bool {
    *QA_PERF_ENABLED.get_or_init(|| std::env::var("LOKAL_QA_PERF").ok().as_deref() == Some("1"))
}

fn cache() -> &'static Mutex<CoverTextureCache> {
    TEX_CACHE.get_or_init(|| {
        Mutex::new(CoverTextureCache {
            textures: HashMap::with_capacity(MAX_TEX_CACHE),
            order: Vec::with_capacity(MAX_TEX_CACHE),
            in_flight: HashSet::new(),
            pending_drops: Vec::new(),
        })
    })
}

pub fn ready_revision() -> u64 {
    READY_REV.load(Ordering::Acquire)
}

fn drain_dropped_images(window: &mut Window) {
    let drops = {
        let mut guard = cache().lock();
        std::mem::take(&mut guard.pending_drops)
    };
    for img in drops {
        let _ = window.drop_image(img);
    }
}

fn art_cache_key(art_path: Option<&str>, tint: RgbColor) -> String {
    match art_path {
        Some(p) if !p.is_empty() && cached_file_exists(p) => p.to_string(),
        _ => format!("__vinyl_{:02x}{:02x}{:02x}", tint.r, tint.g, tint.b),
    }
}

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
            let d = (x as f32 - half).hypot(y as f32 - half) / half;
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

fn rgba_to_bgra(src: &RgbaImage) -> RgbaImage {
    let mut out = RgbaImage::new(src.width(), src.height());
    let s = src.as_raw();
    let d = out.as_mut();
    for i in (0..s.len()).step_by(4) {
        d[i] = s[i + 2];
        d[i + 1] = s[i + 1];
        d[i + 2] = s[i];
        d[i + 3] = s[i + 3];
    }
    out
}

fn ensure_textures_baking(items: Vec<(String, Option<String>, Option<String>, RgbColor)>) {
    let mut todo = Vec::new();
    {
        let mut guard = cache().lock();
        for (key, path, audio_path, tint) in items {
            if !guard.textures.contains_key(&key) && guard.in_flight.insert(key.clone()) {
                todo.push((key, path, audio_path, tint));
            }
        }
    }
    if todo.is_empty() {
        return;
    }

    let workers = todo.len().min(4);
    let chunk_size = (todo.len() + workers - 1) / workers;
    for chunk in todo.chunks(chunk_size) {
        let batch = chunk.to_vec();
        std::thread::spawn(move || {
            for (key, path, audio_path, tint) in batch {
                let bgra = lokal_core::artwork::load_best_artwork_image(
                    path.as_deref(),
                    audio_path.as_deref(),
                    COVER_TEX_DIM,
                )
                .and_then(|img| {
                    lokal_core::artwork::resize_square_bgra_simd(&img, COVER_TEX_DIM).ok()
                })
                .unwrap_or_else(|| rgba_to_bgra(&procedural_vinyl_rgba(tint, 320)));
                let tex = Arc::new(RenderImage::new(vec![Frame::new(bgra)]));

                let mut guard = cache().lock();
                guard.in_flight.remove(&key);
                guard.order.retain(|k| k != &key);
                guard.order.push(key.clone());
                if let Some(old) = guard.textures.insert(key, tex) {
                    guard.pending_drops.push(old);
                }
                while guard.order.len() > MAX_TEX_CACHE {
                    let evict = guard.order.remove(0);
                    if let Some(old) = guard.textures.remove(&evict) {
                        guard.pending_drops.push(old);
                    }
                }
                READY_REV.fetch_add(1, Ordering::Release);
            }
        });
    }
}

/// Advances Cover Flow motion at full vsync frame cadence using real elapsed `Instant`.
/// Returns `true` if another vsync animation frame should be requested.
fn advance_cover_flow(app: &mut LokalApp) -> bool {
    // Auto-snap wheel target cleanly to nearest album after 180ms idle
    if let Some(last_w) = app.cover_flow_wheel_last_at {
        if last_w.elapsed() >= Duration::from_millis(180) {
            app.cover_flow_wheel_last_at = None;
            let n = app.cover_flow_picks.len();
            if n > 0 {
                let base = app.cover_flow_target.unwrap_or(app.cover_flow_pos);
                app.cover_flow_target = Some(base.round().clamp(0.0, (n - 1) as f32));
                if app.cover_flow_last_tick.is_none() {
                    app.cover_flow_last_tick = Some(Instant::now());
                }
            }
        }
    }

    let now = Instant::now();
    let mut animating = app.cover_flow_drag_last_x.is_some() || app.cover_flow_wheel_last_at.is_some();

    if let Some(target) = app.cover_flow_target {
        let dt_ms = app
            .cover_flow_last_tick
            .map(|t| now.duration_since(t).as_secs_f32() * 1000.0)
            .unwrap_or(16.67)
            .clamp(0.5, 48.0);
        app.cover_flow_last_tick = Some(now);
        let diff = target - app.cover_flow_pos;
        if diff.abs() < 0.004 {
            app.cover_flow_pos = target;
            app.cover_flow_target = None;
            app.cover_flow_last_tick = None;
        } else {
            app.cover_flow_pos = flow_wheel_ease(app.cover_flow_pos, target, dt_ms);
            animating = true;
        }
    } else if !animating {
        app.cover_flow_last_tick = None;
    }

    if qa_perf_enabled() {
        if animating {
            if let Some(prev) = app.cover_flow_perf_prev_frame {
                let fdt = now.duration_since(prev).as_secs_f32() * 1000.0;
                if fdt > 0.2 && fdt < 250.0 {
                    tracing::info!(target: "qa_perf", "cover_flow_frame_dt_ms={fdt:.2}");
                }
            }
            app.cover_flow_perf_prev_frame = Some(now);
        } else {
            app.cover_flow_perf_prev_frame = None;
        }
    }

    animating
}

struct DrawCover {
    dist: f32,
    tex: Option<Arc<RenderImage>>,
    fallback_tint: RgbColor,
}

#[inline]
fn bg_with_alpha(bg: Rgba, a: f32) -> Hsla {
    Rgba {
        r: bg.r,
        g: bg.g,
        b: bg.b,
        a: a.clamp(0.0, 1.0),
    }
    .into()
}

pub fn render_cover_flow(
    app: &mut LokalApp,
    window: &mut Window,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    drain_dropped_images(window);

    if app.cover_flow_picks.is_empty() && !app.library.tracks.is_empty() {
        app.refresh_cover_flow_picks();
    }
    let picks = app.cover_flow_picks.clone();
    if picks.is_empty() {
        return div().into_any_element();
    }

    let is_animating = advance_cover_flow(app);
    let count = picks.len();
    let pos = clamp_pos(app.cover_flow_pos, count);
    let active_idx = (pos.round() as usize).min(count - 1);
    let stage_width: f32 = app
        .cover_flow_bounds
        .get()
        .map(|b| f32::from(b.size.width).max(520.0))
        .unwrap_or(1080.0);
    // Match Electron `CoverFlow.jsx`: MAX_SIZE = 320, width * 0.52, height = size * 1.36
    let cover_size: f32 = (stage_width * 0.30).clamp(220.0, 320.0);
    let stage_height: f32 = cover_size * 1.36;
    let reduced = app.settings.performance_mode;
    let spread = flow_responsive_spread(stage_width, cover_size, count, reduced);
    let visible = flow_visible_range(active_idx, count);
    let pixels_per_cover = flow_pixels_per_cover(cover_size, reduced);

    // Schedule async one-shot texture decode for any missing pick
    let mut bake_list = Vec::with_capacity(picks.len());
    for &tidx in &picks {
        if let Some(track) = app.library.tracks.get(tidx) {
            let tint = accent_color_for_index(tidx);
            let key = art_cache_key(track.artwork_path.as_deref(), tint);
            bake_list.push((
                key,
                track.artwork_path.clone(),
                Some(track.file_path.clone()),
                tint,
            ));
        }
    }
    let tex_snapshot: HashMap<String, Arc<RenderImage>> = cache().lock().textures.clone();
    ensure_textures_baking(bake_list);

    // Depth-sort visible covers back-to-front so center cover paints cleanly on top
    let mut order: Vec<usize> = visible.collect();
    order.sort_by(|&a, &b| {
        let da = (a as f32 - pos).abs();
        let db = (b as f32 - pos).abs();
        db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut draw_list = Vec::with_capacity(order.len());
    for idx in order {
        let dist = idx as f32 - pos;
        if dist.abs() >= 4.95 {
            continue;
        }
        let tidx = picks[idx];
        let tint = accent_color_for_index(tidx);
        let tex = app.library.tracks.get(tidx).and_then(|tr| {
            let key = art_cache_key(tr.artwork_path.as_deref(), tint);
            tex_snapshot.get(&key).cloned()
        });
        draw_list.push(DrawCover {
            dist,
            tex,
            fallback_tint: tint,
        });
    }

    let bg_color = p.bg;
    let surface2 = p.surface2;
    let paint_canvas = canvas(
        |_, _, _| (),
        move |stage_bounds: Bounds<Pixels>, (), window: &mut Window, _| {
            let perf_t0 = qa_perf_enabled().then(Instant::now);

            let stage_ox = f32::from(stage_bounds.origin.x);
            let stage_oy = f32::from(stage_bounds.origin.y);
            let sw = f32::from(stage_bounds.size.width).max(1.0);
            let sh_stage = f32::from(stage_bounds.size.height).max(1.0);
            let center_x = sw * 0.5;
            let center_y = sh_stage * 0.50;

            for item in &draw_list {
                let dist = item.dist;
                let abs_d = dist.abs();
                let fade_alpha = (5.0 - abs_d).clamp(0.0, 1.0);

                if abs_d < 0.015 {
                    let left = stage_ox + center_x - cover_size * 0.5;
                    let top = stage_oy + center_y - cover_size * 0.5;
                    let shadow = Bounds {
                        origin: point(px(left + 3.0), px(top + 14.0)),
                        size: Size {
                            width: px(cover_size - 6.0),
                            height: px(cover_size - 2.0),
                        },
                    };
                    window.paint_quad(fill(shadow, rgba(0x0000007a)).corner_radii(Corners::all(px(8.0))));

                    let bounds = Bounds {
                        origin: point(px(left), px(top)),
                        size: Size {
                            width: px(cover_size),
                            height: px(cover_size),
                        },
                    };
                    if let Some(ref tex) = item.tex {
                        let _ = window.paint_image(
                            bounds,
                            bounds,
                            Corners::all(px(6.0)),
                            tex.clone(),
                            0,
                            false,
                        );
                    } else {
                        let fb: Hsla = Rgba {
                            r: item.fallback_tint.r as f32 / 255.0,
                            g: item.fallback_tint.g as f32 / 255.0,
                            b: item.fallback_tint.b as f32 / 255.0,
                            a: 0.35,
                        }
                        .into();
                        window.paint_quad(fill(bounds, fb).corner_radii(Corners::all(px(6.0))));
                    }
                    continue;
                }

                // Pure GPU perspective-correct vertical strips (ZERO CPU pixel work, ZERO upload!)
                let quad = flow_projected_corners(dist, cover_size, reduced, spread);
                let (tl, tr, bl, br) = if quad.top_left.x <= quad.top_right.x {
                    (quad.top_left, quad.top_right, quad.bottom_left, quad.bottom_right)
                } else {
                    (quad.top_right, quad.top_left, quad.bottom_right, quad.bottom_left)
                };
                let x_l = tl.x;
                let span_x = tr.x - x_l;
                if span_x < 2.0 {
                    continue;
                }
                let s_l = tl.scale.max(0.05);
                let s_r = tr.scale.max(0.05);
                let strips: usize = ((span_x * 0.9).ceil() as usize).clamp(40, 112);
                let base_dim = abs_d.min(1.0) * 0.14;

                for s in 0..strips {
                    let a0 = s as f32 / strips as f32;
                    let a1 = (s + 1) as f32 / strips as f32;
                    let am = (a0 + a1) * 0.5;

                    let sx0 = x_l + span_x * a0;
                    let sx1 = x_l + span_x * a1 + if s + 1 < strips { 0.45 } else { 0.0 };
                    let strip_w = (sx1 - sx0).max(0.8);

                    let d0 = (1.0 - a0) * s_l + a0 * s_r;
                    let d1 = (1.0 - a1) * s_l + a1 * s_r;
                    let u0 = if d0 > 1e-4 { ((a0 * s_r) / d0).clamp(0.0, 1.0) } else { a0 };
                    let u1 = if d1 > 1e-4 { ((a1 * s_r) / d1).clamp(0.0, 1.0) } else { a1 };
                    let du = (u1 - u0).max(1e-4);

                    let y_top = tl.y + (tr.y - tl.y) * am;
                    let y_bot = bl.y + (br.y - bl.y) * am;
                    let strip_h = (y_bot - y_top).max(1.0);

                    let full_w = strip_w / du;
                    let full_x = sx0 - u0 * full_w;

                    let strip_bounds = Bounds {
                        origin: point(px(stage_ox + center_x + sx0), px(stage_oy + center_y + y_top)),
                        size: Size {
                            width: px(strip_w),
                            height: px(strip_h),
                        },
                    };
                    let img_bounds = Bounds {
                        origin: point(px(stage_ox + center_x + full_x), px(stage_oy + center_y + y_top)),
                        size: Size {
                            width: px(full_w),
                            height: px(strip_h),
                        },
                    };

                    if let Some(ref tex) = item.tex {
                        let _ = window.paint_image(
                            strip_bounds,
                            img_bounds,
                            Corners::default(),
                            tex.clone(),
                            0,
                            false,
                        );
                    } else {
                        window.paint_quad(fill(strip_bounds, surface2));
                    }

                    // Smooth directional shading on receding edge + distance fade into background
                    let um = (u0 + u1) * 0.5;
                    let recede_t = if dist < 0.0 { um } else { 1.0 - um };
                    let dim_a = (base_dim + recede_t * abs_d.min(1.0) * 0.28).clamp(0.0, 0.55);
                    if dim_a > 0.01 {
                        window.paint_quad(fill(strip_bounds, rgba(((dim_a * 255.0) as u32) & 0xff)));
                    }
                    if fade_alpha < 0.99 {
                        window.paint_quad(fill(strip_bounds, bg_with_alpha(bg_color, 1.0 - fade_alpha)));
                    }
                }
            }

            if is_animating {
                window.request_animation_frame();
            }

            if let Some(t0) = perf_t0 {
                tracing::info!(target: "qa_perf", "cover_flow_paint_us={}", t0.elapsed().as_micros());
            }
        },
    )
    .size_full();

    let stage_w_hit = stage_width;
    let stage = div()
        .id("cover-flow-stage")
        .relative()
        .w_full()
        .h(px(stage_height))
        .overflow_hidden()
        .cursor_grab()
        .child(bounds_tracker(app.cover_flow_bounds.clone()))
        .child(paint_canvas)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let x = f32::from(ev.position.x);
                let t_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64() * 1000.0)
                    .unwrap_or(0.0);
                this.cover_flow_drag_last_x = Some(x);
                this.cover_flow_drag_total = 0.0;
                this.cover_flow_drag_samples.clear();
                this.cover_flow_drag_samples.push(VelocitySample { t_ms, x });
                this.cover_flow_target = None;
                this.cover_flow_wheel_last_at = None;
                this.cover_flow_last_tick = Some(Instant::now());
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let ox = this
                    .cover_flow_bounds
                    .get()
                    .map(|b| f32::from(b.origin.x))
                    .unwrap_or(0.0);
                let rel_x = f32::from(ev.position.x) - ox;
                let n = this.cover_flow_picks.len();
                if n == 0 {
                    return;
                }
                let hit = flow_index_at(
                    rel_x,
                    stage_w_hit,
                    cover_size,
                    this.cover_flow_pos,
                    n,
                    reduced,
                    spread,
                );
                let tidx = this.cover_flow_picks[hit];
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
        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
            if this.cover_flow_drag_total > 6.0 {
                this.cover_flow_drag_total = 0.0;
                return;
            }
            let ox = this
                .cover_flow_bounds
                .get()
                .map(|b| f32::from(b.origin.x))
                .unwrap_or(0.0);
            let rel_x = f32::from(ev.position().x) - ox;
            let n = this.cover_flow_picks.len();
            if n == 0 {
                return;
            }
            let hit = flow_index_at(
                rel_x,
                stage_w_hit,
                cover_size,
                this.cover_flow_pos,
                n,
                reduced,
                spread,
            );
            let active = (this.cover_flow_pos.round() as usize).min(n - 1);
            if hit == active {
                let list = this.cover_flow_picks.clone();
                this.play_list(list, hit, cx);
            } else {
                this.cover_flow_target = Some(hit as f32);
                this.cover_flow_wheel_last_at = None;
                this.cover_flow_last_tick = Some(Instant::now());
                this.cover_flow_flipped = false;
                cx.notify();
            }
        }))
        .on_scroll(cx.listener(move |this, ev: &gpui::ScrollEvent, _, cx| {
            // Stop propagation so wheeling Cover Flow NEVER scrolls the Home page vertically!
            cx.stop_propagation();
            let n = this.cover_flow_picks.len();
            if n == 0 {
                return;
            }
            let delta = ev.delta.pixel_delta(px(34.0));
            let dx = f32::from(delta.x);
            let dy = f32::from(delta.y);
            let dominant = if dx.abs() > dy.abs() { dx } else { dy };
            let next = flow_wheel_target(
                this.cover_flow_pos,
                this.cover_flow_target,
                -dominant,
                pixels_per_cover,
                n,
            );
            this.cover_flow_target = Some(next);
            this.cover_flow_wheel_last_at = Some(Instant::now());
            if this.cover_flow_last_tick.is_none() {
                this.cover_flow_last_tick = Some(Instant::now());
            }
            this.cover_flow_flipped = false;
            cx.notify();
        }));

    let active_track = app.library.tracks.get(picks[active_idx]);
    let active_title = active_track.map(|t| t.title.clone()).unwrap_or_default();
    let active_artist = active_track.map(|t| t.artist.clone()).unwrap_or_default();

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.0))
        .child(stage)
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.0))
                .px(px(24.0))
                .child(
                    div()
                        .text_size(px(18.0))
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
    fn strip_perspective_mapping_is_monotonic_and_covers_full_texture() {
        let quad = flow_projected_corners(1.0, 280.0, false, 1.0);
        let s_l = quad.top_left.scale.max(0.05);
        let s_r = quad.top_right.scale.max(0.05);
        let mut prev_u = 0.0f32;
        for s in 1..=18 {
            let a = s as f32 / 18.0;
            let u = (a * s_r) / ((1.0 - a) * s_l + a * s_r);
            assert!(u > prev_u && u <= 1.0001, "non-monotonic u={u} prev={prev_u}");
            prev_u = u;
        }
        assert!((prev_u - 1.0).abs() < 1e-4);
    }
}
