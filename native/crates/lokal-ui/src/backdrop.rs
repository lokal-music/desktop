//! Apple Music-style right-sidebar blurred color mesh & alpha-masked hero cover.
//! Faithful native port of Electron's `src/components/ArtworkBackdrop.jsx`.
//!
//! All image decoding, grid extraction, blurring, and alpha masking execute off
//! the UI thread. Evicted GPU `RenderImage`s are queued and released via
//! `window.drop_image(...)` to avoid D3D11 texture atlas leaks.

use gpui::{RenderImage, Window};
use image::{Frame, RgbaImage};
use lokal_core::model::RgbColor;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

const MESH_W: u32 = 48;
const MESH_H: u32 = 120;
const HERO_DIM: u32 = 616;
const MAX_CACHED: usize = 6;

#[derive(Clone)]
pub struct BackdropAssets {
    pub mesh: Arc<RenderImage>,
    pub hero_masked: Arc<RenderImage>,
}

struct BackdropCache {
    entries: HashMap<String, BackdropAssets>,
    order: Vec<String>,
    in_flight: HashSet<String>,
    pending_drops: Vec<Arc<RenderImage>>,
}

static BACKDROP_CACHE: OnceLock<Mutex<BackdropCache>> = OnceLock::new();
static READY_REV: AtomicU64 = AtomicU64::new(0);

fn cache() -> &'static Mutex<BackdropCache> {
    BACKDROP_CACHE.get_or_init(|| {
        Mutex::new(BackdropCache {
            entries: HashMap::with_capacity(MAX_CACHED),
            order: Vec::with_capacity(MAX_CACHED),
            in_flight: HashSet::new(),
            pending_drops: Vec::new(),
        })
    })
}

pub fn ready_revision() -> u64 {
    READY_REV.load(Ordering::Acquire)
}

pub fn drain_dropped_images(window: &mut Window) {
    let drops = {
        let mut guard = cache().lock();
        std::mem::take(&mut guard.pending_drops)
    };
    for img in drops {
        let _ = window.drop_image(img);
    }
}

/// Returns cached `(mesh, hero_masked)` for `(track_id, artwork_path)` if ready,
/// otherwise schedules a single background bake job and returns `None`.
pub fn get_or_request(
    track_id: &str,
    artwork_path: Option<&str>,
    audio_path: Option<&str>,
    fallback_tint: RgbColor,
) -> Option<BackdropAssets> {
    let art_str = artwork_path.unwrap_or("");
    let aud_str = audio_path.unwrap_or("");
    let key = format!("{track_id}|{art_str}|{aud_str}");
    let mut guard = cache().lock();
    if let Some(hit) = guard.entries.get(&key).cloned() {
        return Some(hit);
    }
    if guard.in_flight.contains(&key) {
        return None;
    }
    guard.in_flight.insert(key.clone());
    drop(guard);

    let key_job = key.clone();
    let tid_job = track_id.to_string();
    let path_job = artwork_path.map(|s| s.to_string());
    let aud_job = audio_path.map(|s| s.to_string());
    std::thread::spawn(move || {
        let assets = bake_backdrop(&tid_job, path_job.as_deref(), aud_job.as_deref(), fallback_tint);
        let mut guard = cache().lock();
        guard.in_flight.remove(&key_job);
        guard.order.retain(|k| k != &key_job);
        guard.order.push(key_job.clone());
        if let Some(old) = guard.entries.insert(key_job, assets) {
            guard.pending_drops.push(old.mesh);
            guard.pending_drops.push(old.hero_masked);
        }
        while guard.order.len() > MAX_CACHED {
            let evict_key = guard.order.remove(0);
            if let Some(old) = guard.entries.remove(&evict_key) {
                guard.pending_drops.push(old.mesh);
                guard.pending_drops.push(old.hero_masked);
            }
        }
        READY_REV.fetch_add(1, Ordering::Release);
    });
    None
}

fn seeded_next(state: &mut u32) -> f32 {
    *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
    ((*state) % 10000) as f32 / 10000.0
}

fn hash_seed(s: &str) -> u32 {
    let mut h: u32 = 0;
    for b in s.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as u32);
    }
    h
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn sample_grid(grid: &[[[f32; 3]; 6]; 6], u: f32, v: f32) -> [f32; 3] {
    let x = u.clamp(0.0, 1.0) * 5.0;
    let y = v.clamp(0.0, 1.0) * 5.0;
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(5);
    let y1 = (y0 + 1).min(5);
    let tx = smoothstep(x - x0 as f32);
    let ty = smoothstep(y - y0 as f32);
    let mut out = [0.0f32; 3];
    for c in 0..3 {
        let top = grid[y0][x0][c] + (grid[y0][x1][c] - grid[y0][x0][c]) * tx;
        let bot = grid[y1][x0][c] + (grid[y1][x1][c] - grid[y1][x0][c]) * tx;
        out[c] = top + (bot - top) * ty;
    }
    out
}

fn extract_6x6_bottom_first(src: &RgbaImage) -> [[[f32; 3]; 6]; 6] {
    let w = src.width().max(1);
    let h = src.height().max(1);
    let mut grid = [[[18.0f32; 3]; 6]; 6];
    for gy in 0..6 {
        // Row 0 = bottom edge of cover (matches Electron ArtworkBackdrop.jsx)
        let y_start = (5 - gy) * h / 6;
        let y_end = ((6 - gy) * h / 6).max(y_start + 1).min(h);
        for gx in 0..6 {
            let x_start = gx * w / 6;
            let x_end = ((gx + 1) * w / 6).max(x_start + 1).min(w);
            let mut sr = 0.0f32;
            let mut sg = 0.0f32;
            let mut sb = 0.0f32;
            let mut n = 0.0f32;
            for y in y_start..y_end {
                for x in x_start..x_end {
                    let px = src.get_pixel(x, y);
                    sr += px[0] as f32;
                    sg += px[1] as f32;
                    sb += px[2] as f32;
                    n += 1.0;
                }
            }
            if n > 0.0 {
                grid[gy as usize][gx as usize] = [sr / n, sg / n, sb / n];
            }
        }
    }
    grid
}

fn shuffle_rows(mut grid: [[[f32; 3]; 6]; 6], seed: &str) -> [[[f32; 3]; 6]; 6] {
    let mut rng = hash_seed(seed);
    for row_idx in 1..6 {
        let shift = (seeded_next(&mut rng) * 6.0).floor() as usize % 6;
        let orig = grid[row_idx];
        let mut shifted = [[0.0f32; 3]; 6];
        for x in 0..6 {
            shifted[x] = orig[(x + shift) % 6];
        }
        if seeded_next(&mut rng) < 0.5 {
            shifted.reverse();
        }
        grid[row_idx] = shifted;
    }
    grid
}

fn box_blur_rgb(buf: &mut Vec<[f32; 3]>, w: usize, h: usize, radius: usize) {
    let mut tmp = vec![[0.0f32; 3]; w * h];
    let diam = (radius * 2 + 1) as f32;

    // Horizontal pass
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = [0.0f32; 3];
            for k in 0..=(radius * 2) {
                let sx = (x as isize + k as isize - radius as isize).clamp(0, w as isize - 1) as usize;
                let p = buf[row + sx];
                acc[0] += p[0];
                acc[1] += p[1];
                acc[2] += p[2];
            }
            tmp[row + x] = [acc[0] / diam, acc[1] / diam, acc[2] / diam];
        }
    }

    // Vertical pass
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f32; 3];
            for k in 0..=(radius * 2) {
                let sy = (y as isize + k as isize - radius as isize).clamp(0, h as isize - 1) as usize;
                let p = tmp[sy * w + x];
                acc[0] += p[0];
                acc[1] += p[1];
                acc[2] += p[2];
            }
            buf[y * w + x] = [acc[0] / diam, acc[1] / diam, acc[2] / diam];
        }
    }
}

fn build_mesh_bgra(grid: &[[[f32; 3]; 6]; 6]) -> RgbaImage {
    let w = MESH_W as usize;
    let h = MESH_H as usize;
    // Cap extends row 0 above the cover bottom seam (top ~38% of sidebar height)
    let seam_y = (h as f32 * 0.36) as usize;
    let mut buf = vec![[0.0f32; 3]; w * h];
    for y in 0..h {
        let v = if y < seam_y {
            0.0
        } else {
            ((y - seam_y) as f32 / (h - seam_y).max(1) as f32).clamp(0.0, 1.0)
        };
        for x in 0..w {
            let u = if w > 1 { x as f32 / (w - 1) as f32 } else { 0.0 };
            buf[y * w + x] = sample_grid(grid, u, v);
        }
    }

    // 3-pass separable box blur approximates smooth Gaussian blur cleanly
    for _ in 0..3 {
        box_blur_rgb(&mut buf, w, h, 4);
    }

    let mut out = RgbaImage::new(MESH_W, MESH_H);
    let raw = out.as_mut();
    for y in 0..h {
        // Gentle darkening & luminance cap so even pure-white covers produce a rich moody backdrop
        // where white metadata text always has high contrast.
        let vf = y as f32 / (h - 1).max(1) as f32;
        let dim = 0.72 - vf * 0.28;
        for x in 0..w {
            let [r, g, b] = buf[y * w + x];
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let cap = if luma > 135.0 { 135.0 / luma } else { 1.0 };
            let scale = dim * cap;
            let off = (y * w + x) * 4;
            // GPUI RenderImage expects BGRA byte order
            raw[off] = (b * scale).clamp(0.0, 255.0) as u8;
            raw[off + 1] = (g * scale).clamp(0.0, 255.0) as u8;
            raw[off + 2] = (r * scale).clamp(0.0, 255.0) as u8;
            raw[off + 3] = 255;
        }
    }
    out
}

fn build_masked_hero_bgra(src: &RgbaImage) -> RgbaImage {
    let w = src.width();
    let h = src.height();
    let mut out = RgbaImage::new(w, h);
    let sraw = src.as_raw();
    let draw = out.as_mut();
    let fade_start = h as f32 * 0.50;
    let fade_end = h as f32 * 0.98;
    let fade_span = (fade_end - fade_start).max(1.0);

    for y in 0..h {
        let a_f = if (y as f32) <= fade_start {
            1.0
        } else {
            let t = ((y as f32 - fade_start) / fade_span).clamp(0.0, 1.0);
            1.0 - smoothstep(t)
        };
        let a = (a_f * 255.0).round().clamp(0.0, 255.0) as u8;
        for x in 0..w {
            let off = ((y * w + x) * 4) as usize;
            // GPUI RenderImage expects BGRA byte order
            draw[off] = sraw[off + 2];
            draw[off + 1] = sraw[off + 1];
            draw[off + 2] = sraw[off];
            draw[off + 3] = a;
        }
    }
    out
}

fn procedural_fallback_rgba(tint: RgbColor, size: u32) -> RgbaImage {
    let mut img = RgbaImage::new(size, size);
    let half = size as f32 * 0.5;
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 / size as f32;
            let fy = y as f32 / size as f32;
            let mix = (fx * 0.5 + fy * 0.5).clamp(0.0, 1.0);
            let mut r = (tint.r as f32 * (0.72 - mix * 0.42) + 18.0).clamp(0.0, 255.0);
            let mut g = (tint.g as f32 * (0.72 - mix * 0.42) + 18.0).clamp(0.0, 255.0);
            let mut b = (tint.b as f32 * (0.72 - mix * 0.42) + 24.0).clamp(0.0, 255.0);
            let d = ((x as f32 - half).hypot(y as f32 - half)) / half;
            if (d - 0.44).abs() < 0.012 {
                r = (r + 52.0).min(255.0);
                g = (g + 52.0).min(255.0);
                b = (b + 52.0).min(255.0);
            } else if d < 0.12 {
                r = tint.r as f32 * 0.9;
                g = tint.g as f32 * 0.9;
                b = tint.b as f32 * 0.9;
            }
            img.put_pixel(x, y, image::Rgba([r as u8, g as u8, b as u8, 255]));
        }
    }
    img
}

fn bake_backdrop(
    track_id: &str,
    artwork_path: Option<&str>,
    audio_path: Option<&str>,
    tint: RgbColor,
) -> BackdropAssets {
    let hero_rgba = lokal_core::artwork::load_best_artwork_image(artwork_path, audio_path, HERO_DIM)
        .and_then(|d| lokal_core::artwork::resize_square_simd(&d, HERO_DIM).ok())
        .map(|d| d.to_rgba8())
        .unwrap_or_else(|| procedural_fallback_rgba(tint, HERO_DIM));

    let grid = shuffle_rows(extract_6x6_bottom_first(&hero_rgba), track_id);
    let mesh_bgra = build_mesh_bgra(&grid);
    let hero_bgra = build_masked_hero_bgra(&hero_rgba);

    BackdropAssets {
        mesh: Arc::new(RenderImage::new(vec![Frame::new(mesh_bgra)])),
        hero_masked: Arc::new(RenderImage::new(vec![Frame::new(hero_bgra)])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backdrop_mesh_and_masked_hero_have_expected_dimensions_and_alpha_fade() {
        let src = procedural_fallback_rgba(RgbColor { r: 160, g: 80, b: 220 }, 64);
        let grid = shuffle_rows(extract_6x6_bottom_first(&src), "track-1");
        let mesh = build_mesh_bgra(&grid);
        assert_eq!(mesh.dimensions(), (MESH_W, MESH_H));
        assert_eq!(mesh.get_pixel(0, 0)[3], 255);
        assert_eq!(mesh.get_pixel(MESH_W - 1, MESH_H - 1)[3], 255);

        let masked = build_masked_hero_bgra(&src);
        assert_eq!(masked.dimensions(), (64, 64));
        assert_eq!(masked.get_pixel(32, 8)[3], 255, "top of cover must be fully opaque");
        assert!(masked.get_pixel(32, 63)[3] < 16, "bottom edge must dissolve to transparent");
    }
}
