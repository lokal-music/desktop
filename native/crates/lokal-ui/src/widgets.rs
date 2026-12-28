use crate::theme::{ThemePalette, mix_card_gradient, rgb_with_alpha};
use gpui::{
    AnyElement, Bounds, InteractiveElement, IntoElement, ObjectFit, ParentElement, Pixels, Styled,
    StyledImage, canvas, div, img, px, rgba,
};
use lokal_core::dsp::SPECTRUM_BANDS;
use lokal_core::model::{QualityTier, RgbColor};
use parking_lot::Mutex;
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;

static ART_EXISTS_CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();

/// Caches `Path::exists()` checks in memory so 30fps playback & scrolling performs
/// ZERO `stat()` syscalls per frame.
pub fn cached_file_exists(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let cache = ART_EXISTS_CACHE.get_or_init(|| Mutex::new(HashMap::with_capacity(512)));
    let mut guard = cache.lock();
    if let Some(&exists) = guard.get(path) {
        return exists;
    }
    if guard.len() > 8192 {
        guard.clear();
    }
    let exists = PathBuf::from(path).exists();
    guard.insert(path.to_string(), exists);
    exists
}

pub fn invalidate_artwork_cache() {
    if let Some(cache) = ART_EXISTS_CACHE.get() {
        cache.lock().clear();
    }
}

pub fn quality_badge(tier: QualityTier, p: ThemePalette) -> AnyElement {
    let (bg, border, fg) = p.quality_colors(tier);
    div()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(11.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(tier.label())
        .into_any_element()
}

pub fn artwork_box(
    artwork_path: Option<&str>,
    size_px: f32,
    radius_px: f32,
    tint: RgbColor,
    p: ThemePalette,
) -> AnyElement {
    artwork_box_with_source(artwork_path, None, size_px, radius_px, tint, p)
}

pub fn artwork_box_with_source(
    artwork_path: Option<&str>,
    audio_path: Option<&str>,
    size_px: f32,
    radius_px: f32,
    tint: RgbColor,
    p: ThemePalette,
) -> AnyElement {
    let base = div()
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .rounded(px(radius_px))
        .overflow_hidden()
        .border_1()
        .border_color(rgba(0xffffff1a))
        .bg(p.surface2);

    if let Some(tex) = crate::artwork_cache::get_or_request(artwork_path, audio_path, size_px) {
        return base
            .child(
                img(tex)
                    .w(px(size_px))
                    .h(px(size_px))
                    .rounded(px(radius_px))
                    .object_fit(ObjectFit::Cover),
            )
            .into_any_element();
    }

    if let Some(path) = artwork_path {
        if cached_file_exists(path) {
            let best_path = lokal_core::artwork::resolve_high_res_artwork_path(path);
            return base
                .child(
                    img(best_path)
                        .w(px(size_px))
                        .h(px(size_px))
                        .rounded(px(radius_px))
                        .object_fit(ObjectFit::Cover),
                )
                .into_any_element();
        }
    }

    // Sleek procedural vinyl cover fallback
    let inner_ring = (size_px * 0.44).max(14.0);
    let core_dot = (size_px * 0.14).max(5.0);
    base.bg(mix_card_gradient(tint))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(inner_ring))
                .h(px(inner_ring))
                .rounded_full()
                .border_1()
                .border_color(rgba(0xffffff38))
                .bg(rgba(0x00000048))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(core_dot))
                        .h(px(core_dot))
                        .rounded_full()
                        .bg(rgb_with_alpha(tint, 0.95)),
                ),
        )
        .into_any_element()
}

/// Lokal's signature 2x2 album-art mix collage (seen on Home → Your Mixes).
pub fn mix_collage(
    artworks: &[String],
    size_px: f32,
    accent: RgbColor,
    p: ThemePalette,
) -> AnyElement {
    let valid: Vec<String> = artworks
        .iter()
        .filter(|path| cached_file_exists(path))
        .take(4)
        .cloned()
        .collect();

    let half = size_px / 2.0;

    let tile = |path: &str, sz: f32| -> AnyElement {
        if let Some(tex) = crate::artwork_cache::get_or_request(Some(path), None, sz) {
            img(tex).w(px(sz)).h(px(sz)).object_fit(ObjectFit::Cover).into_any_element()
        } else {
            let best = lokal_core::artwork::resolve_high_res_artwork_path(path);
            img(best).w(px(sz)).h(px(sz)).object_fit(ObjectFit::Cover).into_any_element()
        }
    };

    if valid.len() >= 4 {
        return div()
            .w(px(size_px))
            .h(px(size_px))
            .rounded(px(12.0))
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0xffffff18))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .child(tile(&valid[0], half))
                    .child(tile(&valid[1], half)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .child(tile(&valid[2], half))
                    .child(tile(&valid[3], half)),
            )
            .into_any_element();
    }

    if let Some(first) = valid.into_iter().next() {
        return div()
            .w(px(size_px))
            .h(px(size_px))
            .rounded(px(12.0))
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0xffffff18))
            .child(tile(&first, size_px))
            .into_any_element();
    }

    // Geometric synth-inspired procedural cover when no art files exist yet
    let s1 = rgb_with_alpha(accent, 0.85);
    let s2 = rgb_with_alpha(
        RgbColor {
            r: accent.g,
            g: accent.b.saturating_add(30),
            b: accent.r,
        },
        0.72,
    );
    let s3 = rgb_with_alpha(
        RgbColor {
            r: (accent.r / 2).max(24),
            g: (accent.g / 2).max(20),
            b: (accent.b / 2 + 45).min(255),
        },
        0.92,
    );
    let s4 = p.surface3;

    div()
        .w(px(size_px))
        .h(px(size_px))
        .rounded(px(12.0))
        .overflow_hidden()
        .border_1()
        .border_color(rgba(0xffffff18))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_row()
                .child(
                    div()
                        .w(px(half))
                        .h(px(half))
                        .bg(s1)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().w(px(half * 0.5)).h(px(half * 0.5)).rounded_full().bg(rgba(0x00000038))),
                )
                .child(div().w(px(half)).h(px(half)).bg(s3)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .child(div().w(px(half)).h(px(half)).bg(s4))
                .child(
                    div()
                        .w(px(half))
                        .h(px(half))
                        .bg(s2)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().w(px(half * 0.35)).h(px(half * 0.35)).rounded_full().bg(rgba(0xffffff44))),
                ),
        )
        .into_any_element()
}

/// Real-time 32-band FFT audio spectrum visualizer driven by `lokal-core`.
pub fn spectrum_bars(
    bands: &[f32; SPECTRUM_BANDS],
    accent: gpui::Rgba,
    bar_width: f32,
    max_height: f32,
    gap_px: f32,
) -> AnyElement {
    let mut row = div()
        .flex()
        .flex_row()
        .items_end()
        .h(px(max_height))
        .gap(px(gap_px));

    for (i, &level) in bands.iter().enumerate() {
        let clamped = level.clamp(0.0, 1.0);
        let h = (clamped * max_height).max(2.0);
        let color = if clamped > 0.72 {
            accent
        } else if i % 2 == 0 {
            rgba(((accent.r * 255.0) as u32) << 24 | ((accent.g * 255.0) as u32) << 16 | ((accent.b * 255.0) as u32) << 8 | 0xc8)
        } else {
            rgba(((accent.r * 255.0) as u32) << 24 | ((accent.g * 255.0) as u32) << 16 | ((accent.b * 255.0) as u32) << 8 | 0x85)
        };
        row = row.child(
            div()
                .w(px(bar_width))
                .h(px(h))
                .rounded(px(4.0))
                .bg(color),
        );
    }

    row.into_any_element()
}

/// Helper element that records its last laid-out `Bounds<Pixels>` into an `Rc<Cell<...>>`
/// so parent click/drag handlers can map `event.position.x` cleanly to a `0.0..=1.0` ratio.
pub fn bounds_tracker(slot: Rc<Cell<Option<Bounds<Pixels>>>>) -> AnyElement {
    canvas(
        move |bounds, _, _| {
            slot.set(Some(bounds));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

pub fn ratio_from_x(bounds_slot: &Rc<Cell<Option<Bounds<Pixels>>>>, click_x: Pixels) -> Option<f32> {
    let b = bounds_slot.get()?;
    let w: f32 = b.size.width.into();
    if w <= 1.0 {
        return None;
    }
    let rel: f32 = (click_x - b.origin.x).into();
    Some((rel / w).clamp(0.0, 1.0))
}

pub fn ratio_from_y_inverted(
    bounds_slot: &Rc<Cell<Option<Bounds<Pixels>>>>,
    click_y: Pixels,
) -> Option<f32> {
    let b = bounds_slot.get()?;
    let h: f32 = b.size.height.into();
    if h <= 1.0 {
        return None;
    }
    let rel: f32 = (click_y - b.origin.y).into();
    Some((1.0 - rel / h).clamp(0.0, 1.0))
}

pub fn pill_button(label: impl Into<String>, active: bool, p: ThemePalette) -> gpui::Div {
    let label = label.into();
    let d = div()
        .px(px(12.0))
        .py(px(4.0))
        .rounded(px(999.0))
        .text_size(px(12.0))
        .font_weight(if active {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::MEDIUM
        })
        .cursor_pointer();

    if active {
        d.bg(p.accent).text_color(p.accent_fg).child(label)
    } else {
        d.bg(p.surface2)
            .border_1()
            .border_color(p.border)
            .text_color(p.muted)
            .hover(move |s| s.bg(p.surface3).text_color(p.text))
            .child(label)
    }
}

pub fn accent_color_for_index(idx: usize) -> RgbColor {
    const PALETTE: [RgbColor; 6] = [
        RgbColor { r: 232, g: 255, b: 87 },
        RgbColor { r: 124, g: 106, b: 255 },
        RgbColor { r: 255, g: 159, b: 67 },
        RgbColor { r: 88, g: 166, b: 255 },
        RgbColor { r: 61, g: 220, b: 132 },
        RgbColor { r: 255, g: 87, b: 127 },
    ];
    PALETTE[idx % PALETTE.len()]
}

/// Procedural v2 CD brand mark (used when the tracked PNG icon is absent or in compact headers).
pub fn cd_brand_mark(size_px: f32, accent: gpui::Rgba) -> AnyElement {
    let mid = size_px * 0.42;
    let hole = (size_px * 0.19).max(4.0);
    div()
        .w(px(size_px))
        .h(px(size_px))
        .rounded_full()
        .flex_shrink_0()
        .border_1()
        .border_color(rgba(0xffffff33))
        .bg(crate::theme::flow_orb_gradient(accent))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(mid))
                .h(px(mid))
                .rounded_full()
                .border_1()
                .border_color(rgba(0xffffff66))
                .bg(rgba(0x0a0a0acc))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(hole))
                        .h(px(hole))
                        .rounded_full()
                        .bg(rgba(0x000000ee))
                        .border_1()
                        .border_color(rgba(0xffffff44)),
                ),
        )
        .into_any_element()
}

/// Interactive Waveform seekbar matching Electron's `Waveform.jsx`.
pub fn waveform_seekbar(
    peaks: &[f32],
    progress_ratio: f32,
    height_px: f32,
    accent: gpui::Rgba,
    p: ThemePalette,
) -> AnyElement {
    let played = progress_ratio.clamp(0.0, 1.0);
    let count = peaks.len().max(1);
    let mut row = div()
        .w_full()
        .h(px(height_px))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0));

    for (i, &amp) in peaks.iter().enumerate() {
        let bar_pos = (i as f32 + 0.5) / count as f32;
        let is_played = bar_pos <= played;
        let h = (amp.clamp(0.08, 1.0) * height_px * 0.88).max(3.0);
        let color: gpui::Hsla = if is_played {
            accent.into()
        } else if p.is_light {
            rgba(0x00000028).into()
        } else {
            rgba(0xffffff2e).into()
        };
        row = row.child(
            div()
                .flex_1()
                .h(px(h))
                .rounded(px(999.0))
                .bg(color),
        );
    }
    row.into_any_element()
}

/// Dual drifting rings indicator matching Electron's `MixingMark.jsx` (AutoMix active).
pub fn mixing_mark(phase_secs: f32, accent: gpui::Rgba) -> AnyElement {
    let drift = (phase_secs * 2.1).sin() * 2.5;
    div()
        .relative()
        .w(px(18.0))
        .h(px(10.0))
        .flex_shrink_0()
        .child(
            div()
                .absolute()
                .left(px(drift.max(0.0)))
                .top(px(0.0))
                .w(px(10.0))
                .h(px(10.0))
                .rounded_full()
                .border_1()
                .border_color(accent),
        )
        .child(
            div()
                .absolute()
                .right(px(drift.max(0.0)))
                .top(px(0.0))
                .w(px(10.0))
                .h(px(10.0))
                .rounded_full()
                .border_1()
                .border_color(rgba(0xffffff99)),
        )
        .into_any_element()
}

/// 3 liquid droplet lyric break dots matching Electron's `LyricBreakDots.jsx`.
pub fn lyric_break_dots(
    frame: &lokal_core::lyrics_physics::BreakDotsFrame,
    scale: f32,
) -> AnyElement {
    let s = scale.clamp(0.4, 2.2);
    let w = lokal_core::lyrics_physics::DOTS_WIDTH * s;
    let h = lokal_core::lyrics_physics::DOTS_HEIGHT * s;
    let mut box_el = div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_shrink_0();

    if !frame.visible {
        return box_el.into_any_element();
    }

    for dot in &frame.dots {
        let r = (dot.r * s).max(1.0);
        let alpha = (frame.alpha * (0.28 + 0.72 * dot.b)).clamp(0.0, 1.0);
        let left = dot.x * s - r;
        let top = dot.y * s - r;
        box_el = box_el.child(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(r * 2.0))
                .h(px(r * 2.0))
                .rounded_full()
                .bg(gpui::Rgba {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: alpha,
                }),
        );
    }
    box_el.into_any_element()
}

/// Radial heart burst ring matching Electron's `LikeBurst.jsx` (0.0..=1.0 progress).
pub fn like_burst_dots(progress: f32, accent: gpui::Rgba) -> AnyElement {
    let t = progress.clamp(0.0, 1.0);
    let mut container = div().relative().w(px(36.0)).h(px(36.0));
    if t <= 0.0 || t >= 1.0 {
        return container.into_any_element();
    }
    let radius = 8.0 + t * 14.0;
    let dot_size = (4.5 * (1.0 - t)).max(1.0);
    let alpha = (1.0 - t).powf(0.8);
    for i in 0..8 {
        let angle = (i as f32 / 8.0) * std::f32::consts::TAU;
        let cx = 18.0 + angle.cos() * radius - dot_size * 0.5;
        let cy = 18.0 + angle.sin() * radius - dot_size * 0.5;
        container = container.child(
            div()
                .absolute()
                .left(px(cx))
                .top(px(cy))
                .w(px(dot_size))
                .h(px(dot_size))
                .rounded_full()
                .bg(gpui::Rgba {
                    r: accent.r,
                    g: accent.g,
                    b: accent.b,
                    a: alpha,
                }),
        );
    }
    container.into_any_element()
}

/// Chromatic EQ frequency response curve visualizer (`-15 dB .. +15 dB`).
pub fn eq_response_curve(db_points: &[f32], height_px: f32, accent: gpui::Rgba, p: ThemePalette) -> AnyElement {
    let mut row = div()
        .relative()
        .w_full()
        .h(px(height_px))
        .rounded(px(12.0))
        .bg(p.bg)
        .border_1()
        .border_color(p.border)
        .overflow_hidden()
        .flex()
        .flex_row()
        .items_center()
        .px(px(8.0))
        .gap(px(2.0));

    // Zero-dB center line
    row = row.child(
        div()
            .absolute()
            .left(px(0.0))
            .right(px(0.0))
            .top(px(height_px * 0.5))
            .h(px(1.0))
            .bg(p.border),
    );

    for &db in db_points {
        let norm = (db / 15.0).clamp(-1.0, 1.0);
        let y_offset = -norm * (height_px * 0.38);
        let color: gpui::Hsla = if norm.abs() < 0.05 {
            p.muted2.into()
        } else {
            accent.into()
        };
        row = row.child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(3.0))
                        .h(px(3.0))
                        .rounded_full()
                        .mt(px(y_offset.max(0.0)))
                        .mb(px((-y_offset).max(0.0)))
                        .bg(color),
                ),
        );
    }
    row.into_any_element()
}

/// Aspect-ratio-preserving rectangular artwork box (e.g. 16:9 YouTube video thumbnails).
pub fn artwork_rect_box(
    artwork_url: Option<&str>,
    w_px: f32,
    h_px: f32,
    radius_px: f32,
    tint: RgbColor,
    p: ThemePalette,
) -> AnyElement {
    let base = div()
        .w(px(w_px))
        .h(px(h_px))
        .flex_shrink_0()
        .rounded(px(radius_px))
        .overflow_hidden()
        .bg(p.surface2);

    if let Some(tex) = crate::artwork_cache::get_or_request(artwork_url, None, w_px.max(h_px)) {
        return base
            .child(
                img(tex)
                    .w(px(w_px))
                    .h(px(h_px))
                    .rounded(px(radius_px))
                    .object_fit(ObjectFit::Cover),
            )
            .into_any_element();
    }

    if let Some(path) = artwork_url {
        if !path.starts_with("http://") && !path.starts_with("https://") && cached_file_exists(path) {
            return base
                .child(
                    img(lokal_core::artwork::resolve_high_res_artwork_path(path))
                        .w(px(w_px))
                        .h(px(h_px))
                        .rounded(px(radius_px))
                        .object_fit(ObjectFit::Cover),
                )
                .into_any_element();
        }
    }

    base.bg(mix_card_gradient(tint))
        .flex()
        .items_center()
        .justify_center()
        .child(crate::icons::icon(crate::icons::DISC, (h_px * 0.30).clamp(18.0, 42.0), rgba(0xffffff66)))
        .into_any_element()
}

/// 1:1 Electron `PlaylistCover.jsx`: renders Liked Songs heart, custom playlist
/// cover photo, 2x2 mosaic of up to 4 distinct track covers, single full cover, or placeholder.
pub fn playlist_cover_box(
    cover_path: Option<&str>,
    track_artworks: &[String],
    size_px: f32,
    radius_px: f32,
    is_liked: bool,
    tint: RgbColor,
    p: ThemePalette,
) -> AnyElement {
    if is_liked {
        return div()
            .w(px(size_px))
            .h(px(size_px))
            .flex_shrink_0()
            .rounded(px(radius_px))
            .bg(p.accent_dim)
            .border_1()
            .border_color(p.border)
            .flex()
            .items_center()
            .justify_center()
            .child(crate::icons::icon(
                crate::icons::HEART_FILLED,
                (size_px * 0.42).max(12.0),
                p.accent,
            ))
            .into_any_element();
    }

    if let Some(cp) = cover_path.filter(|s| !s.trim().is_empty()) {
        return artwork_box(Some(cp), size_px, radius_px, tint, p);
    }

    let mut distinct: Vec<&str> = Vec::with_capacity(4);
    for a in track_artworks {
        if a.is_empty() || distinct.contains(&a.as_str()) {
            continue;
        }
        distinct.push(a.as_str());
        if distinct.len() == 4 {
            break;
        }
    }

    if distinct.is_empty() {
        return div()
            .w(px(size_px))
            .h(px(size_px))
            .flex_shrink_0()
            .rounded(px(radius_px))
            .bg(p.surface2)
            .border_1()
            .border_color(rgba(0xffffff1a))
            .flex()
            .items_center()
            .justify_center()
            .child(crate::icons::icon(
                crate::icons::LIST_MUSIC,
                (size_px * 0.40).max(12.0),
                p.muted,
            ))
            .into_any_element();
    }

    if distinct.len() < 4 {
        return artwork_box(Some(distinct[0]), size_px, radius_px, tint, p);
    }

    let cell = size_px * 0.5;
    let tile = |art: &str| -> AnyElement {
        if let Some(tex) = crate::artwork_cache::get_or_request(Some(art), None, cell) {
            img(tex)
                .w(px(cell))
                .h(px(cell))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            div()
                .w(px(cell))
                .h(px(cell))
                .bg(p.surface2)
                .into_any_element()
        }
    };

    div()
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .rounded(px(radius_px))
        .overflow_hidden()
        .border_1()
        .border_color(rgba(0xffffff1a))
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .h(px(cell))
                .flex()
                .flex_row()
                .child(tile(distinct[0]))
                .child(tile(distinct[1])),
        )
        .child(
            div()
                .w_full()
                .h(px(cell))
                .flex()
                .flex_row()
                .child(tile(distinct[2]))
                .child(tile(distinct[3])),
        )
        .into_any_element()
}

/// Marquee horizontal scroll offset helper matching Electron's `MarqueeText.jsx`.
pub fn marquee_display(text: &str, max_chars: usize, time_secs: f32) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars || max_chars < 6 {
        return text.to_string();
    }
    let overflow = chars.len() - max_chars;
    let cycle = (overflow as f32 * 0.28 + 3.0).max(4.0);
    let u = (time_secs % (cycle * 2.0)) / cycle;
    let ping_pong = if u <= 1.0 { u } else { 2.0 - u };
    let eased = if ping_pong < 0.18 {
        0.0
    } else if ping_pong > 0.82 {
        1.0
    } else {
        (ping_pong - 0.18) / 0.64
    };
    let start = (eased * overflow as f32).round() as usize;
    let end = (start + max_chars).min(chars.len());
    chars[start..end].iter().collect()
}
