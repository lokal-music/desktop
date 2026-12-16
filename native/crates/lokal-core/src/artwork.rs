use crate::model::RgbColor;
use anyhow::Result;
use fast_image_resize::images::Image;
use fast_image_resize::{IntoImageView, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, ImageReader};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Fast SIMD thumbnail generator + dominant color extractor.
/// Directly addresses the thumbnail CPU bottleneck highlighted in NativeTube's profiler.
pub struct ArtworkPipeline {
    cache_dir: PathBuf,
    color_cache: Mutex<HashMap<String, RgbColor>>,
}

impl ArtworkPipeline {
    pub fn new(cache_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&cache_dir);
        Self {
            cache_dir,
            color_cache: Mutex::new(HashMap::new()),
        }
    }

    /// Generate (or return cached) square SIMD-resized PNG thumbnail at `size x size`.
    pub fn thumbnail_path(&self, source_path: &str, size: u32) -> Option<PathBuf> {
        let src = Path::new(source_path);
        if !src.exists() {
            return None;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        source_path.hash(&mut hasher);
        size.hash(&mut hasher);
        if let Ok(meta) = std::fs::metadata(src) {
            meta.len().hash(&mut hasher);
        }
        let key = format!("{:016x}_{size}.png", hasher.finish());
        let out_path = self.cache_dir.join(key);
        if out_path.exists() {
            return Some(out_path);
        }

        if let Ok(img) = ImageReader::open(src).and_then(|r| r.with_guessed_format()).map_err(anyhow::Error::from).and_then(|r| Ok(r.decode()?)) {
            if let Ok(resized) = resize_square_simd(&img, size) {
                let _ = resized.save(&out_path);
                return Some(out_path);
            }
        }
        Some(src.to_path_buf())
    }

    /// Extract a rich, vibrant accent color from album art (for dynamic right-panel & player tint).
    pub fn dominant_color(&self, source_path: &str) -> RgbColor {
        if let Some(c) = self.color_cache.lock().get(source_path).copied() {
            return c;
        }
        let color = extract_vibrant_color_from_path(source_path).unwrap_or(RgbColor::DEFAULT_ACCENT);
        self.color_cache
            .lock()
            .insert(source_path.to_string(), color);
        color
    }
}

pub fn resize_square_simd(img: &DynamicImage, target_size: u32) -> Result<DynamicImage> {
    let w = img.width();
    let h = img.height();
    let side = w.min(h).max(1);
    let x = (w.saturating_sub(side)) / 2;
    let y = (h.saturating_sub(side)) / 2;
    let cropped = img.crop_imm(x, y, side, side);

    let pixel_type = cropped
        .pixel_type()
        .unwrap_or(fast_image_resize::PixelType::U8x4);
    let rgba = cropped.to_rgba8();
    let src_image = Image::from_vec_u8(side, side, rgba.into_raw(), fast_image_resize::PixelType::U8x4)?;
    let _ = pixel_type;
    let mut dst_image = Image::new(target_size, target_size, fast_image_resize::PixelType::U8x4);

    let mut resizer = Resizer::new();
    resizer.resize(
        &src_image,
        &mut dst_image,
        &ResizeOptions::new().resize_alg(ResizeAlg::Convolution(
            fast_image_resize::FilterType::Lanczos3,
        )),
    )?;

    let out = image::RgbaImage::from_raw(target_size, target_size, dst_image.into_vec())
        .ok_or_else(|| anyhow::anyhow!("failed to assemble resized rgba image"))?;
    Ok(DynamicImage::ImageRgba8(out))
}

pub fn extract_vibrant_color_from_path(path: &str) -> Option<RgbColor> {
    let img = ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    Some(extract_vibrant_color(&img))
}

pub fn extract_vibrant_color(img: &DynamicImage) -> RgbColor {
    let small = img.thumbnail(32, 32).to_rgb8();
    let mut best_score = -1.0f32;
    let mut best = RgbColor::DEFAULT_ACCENT;
    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut count = 0u64;

    for px in small.pixels() {
        let [r, g, b] = px.0;
        sum_r += r as u64;
        sum_g += g as u64;
        sum_b += b as u64;
        count += 1;

        let rf = r as f32 / 255.0;
        let gf = g as f32 / 255.0;
        let bf = b as f32 / 255.0;
        let max = rf.max(gf).max(bf);
        let min = rf.min(gf).min(bf);
        let sat = if max > 0.001 { (max - min) / max } else { 0.0 };
        let lum = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;

        // Favor rich, saturated mid-tones that look awesome as dark UI ambient washes
        if lum > 0.14 && lum < 0.85 {
            let lum_weight = 1.0 - (lum - 0.45).abs() * 1.4;
            let score = sat * sat * 2.0 + lum_weight.max(0.0);
            if score > best_score {
                best_score = score;
                best = RgbColor { r, g, b };
            }
        }
    }

    if best_score < 0.15 && count > 0 {
        return RgbColor {
            r: (sum_r / count).clamp(40, 220) as u8,
            g: (sum_g / count).clamp(40, 220) as u8,
            b: (sum_b / count).clamp(40, 220) as u8,
        };
    }

    best
}
