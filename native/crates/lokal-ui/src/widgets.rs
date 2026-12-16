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
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(10.0))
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
    let base = div()
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .rounded(px(radius_px))
        .overflow_hidden()
        .border_1()
        .border_color(rgba(0xffffff1a))
        .bg(p.surface2);

    if let Some(path) = artwork_path {
        if cached_file_exists(path) {
            return base
                .child(
                    img(PathBuf::from(path))
                        .w(px(size_px))
                        .h(px(size_px))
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
    let valid: Vec<PathBuf> = artworks
        .iter()
        .filter(|path| cached_file_exists(path))
        .map(PathBuf::from)
        .take(4)
        .collect();

    let half = size_px / 2.0;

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
                    .child(img(valid[0].clone()).w(px(half)).h(px(half)).object_fit(ObjectFit::Cover))
                    .child(img(valid[1].clone()).w(px(half)).h(px(half)).object_fit(ObjectFit::Cover)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .child(img(valid[2].clone()).w(px(half)).h(px(half)).object_fit(ObjectFit::Cover))
                    .child(img(valid[3].clone()).w(px(half)).h(px(half)).object_fit(ObjectFit::Cover)),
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
            .child(img(first).w(px(size_px)).h(px(size_px)).object_fit(ObjectFit::Cover))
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
                .rounded(px(2.0))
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
        .py(px(5.0))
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
