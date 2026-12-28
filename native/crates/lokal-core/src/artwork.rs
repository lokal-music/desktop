use crate::model::RgbColor;
use anyhow::Result;
use fast_image_resize::images::Image;
use fast_image_resize::{IntoImageView, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, ImageReader, RgbaImage};
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

const FOLDER_COVER_NAMES: [&str; 6] = [
    "cover.jpg",
    "cover.png",
    "folder.jpg",
    "folder.png",
    "front.jpg",
    "front.png",
];

/// Resolves Electron's `150x150` WebP thumbnails (`t-*.webp`) to their full-resolution
/// sibling `.jpg`/`.jpeg`/`.png` file when one exists on disk and is larger.
pub fn resolve_high_res_artwork_path(artwork_path: &str) -> PathBuf {
    let orig = PathBuf::from(artwork_path);
    let is_webp = orig
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("webp"))
        .unwrap_or(false);
    if !is_webp {
        return orig;
    }
    let Some(parent) = orig.parent() else {
        return orig;
    };
    let Some(stem) = orig.file_stem().and_then(|s| s.to_str()) else {
        return orig;
    };

    let orig_len = std::fs::metadata(&orig).map(|m| m.len()).unwrap_or(0);
    let mut best_path = orig.clone();
    let mut best_len = orig_len;

    let mut stems = vec![stem.to_string()];
    if let Some(stripped) = stem.strip_prefix("t-") {
        stems.push(stripped.to_string());
    }
    for s in stems {
        for ext in ["jpg", "jpeg", "png"] {
            let cand = parent.join(format!("{s}.{ext}"));
            if let Ok(meta) = std::fs::metadata(&cand) {
                if meta.is_file() && meta.len() > best_len {
                    best_len = meta.len();
                    best_path = cand;
                }
            }
        }
    }
    best_path
}

/// Extracts the largest embedded cover picture directly from an audio file (FLAC/MP3/M4A/Opus).
pub fn extract_embedded_artwork(audio_path: &Path) -> Option<DynamicImage> {
    if !audio_path.is_file() {
        return None;
    }
    let tagged = Probe::open(audio_path).ok()?.read().ok()?;
    let mut best_bytes: Option<&[u8]> = None;
    for tag in tagged.tags() {
        for pic in tag.pictures() {
            let data = pic.data();
            if data.len() > best_bytes.map(|b| b.len()).unwrap_or(0) {
                best_bytes = Some(data);
            }
        }
    }
    let bytes = best_bytes?;
    image::load_from_memory(bytes).ok()
}

fn find_folder_cover_image(audio_path: &Path) -> Option<DynamicImage> {
    let dir = audio_path.parent()?;
    for name in FOLDER_COVER_NAMES {
        let cand = dir.join(name);
        if cand.is_file() {
            if let Ok(img) = ImageReader::open(&cand)
                .and_then(|r| r.with_guessed_format())
                .map_err(anyhow::Error::from)
                .and_then(|r| Ok(r.decode()?))
            {
                return Some(img);
            }
        }
    }
    None
}

/// Loads the highest-resolution cover available from:
/// 1) `artwork_path` upgraded via `resolve_high_res_artwork_path`,
/// 2) embedded cover inside `audio_file_path` (when cached art is missing or < 360px),
/// 3) folder cover (`cover.jpg`, `folder.jpg`, `front.jpg`, etc.).
pub fn load_best_artwork_image(
    artwork_path: Option<&str>,
    audio_file_path: Option<&str>,
    min_desired_dim: u32,
) -> Option<DynamicImage> {
    let threshold = min_desired_dim.min(360);
    let mut best: Option<DynamicImage> = None;

    if let Some(p) = artwork_path.filter(|s| !s.is_empty()) {
        if p.starts_with("http://") || p.starts_with("https://") {
            if let Some(remote_img) = load_remote_artwork_cached(p) {
                best = Some(remote_img);
            }
        } else {
            let resolved = resolve_high_res_artwork_path(p);
            if let Ok(img) = ImageReader::open(&resolved)
                .and_then(|r| r.with_guessed_format())
                .map_err(anyhow::Error::from)
                .and_then(|r| Ok(r.decode()?))
            {
                best = Some(img);
            }
        }
    }

    let cur_max = best.as_ref().map(|i| i.width().max(i.height())).unwrap_or(0);
    if cur_max < threshold {
        if let Some(fp) = audio_file_path.filter(|s| !s.is_empty()) {
            let ap = Path::new(fp);
            if let Some(embedded) = extract_embedded_artwork(ap) {
                let emb_max = embedded.width().max(embedded.height());
                if emb_max > cur_max {
                    best = Some(embedded);
                }
            }
            let cur_max2 = best.as_ref().map(|i| i.width().max(i.height())).unwrap_or(0);
            if cur_max2 < threshold {
                if let Some(folder_img) = find_folder_cover_image(ap) {
                    if folder_img.width().max(folder_img.height()) > cur_max2 {
                        best = Some(folder_img);
                    }
                }
            }
        }
    }
    best
}

/// Disk-cached HTTP artwork loader (6s timeout, 10 MiB cap, atomic temp write).
/// Keeps remote release covers snappy across restarts without blocking the UI thread.
pub fn load_remote_artwork_cached(url: &str) -> Option<DynamicImage> {
    use sha1::{Digest, Sha1};
    let cache_dir = dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Lokal-Rust")
        .join("remote-art");
    let _ = std::fs::create_dir_all(&cache_dir);

    let mut hasher = Sha1::new();
    hasher.update(url.as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let dest = cache_dir.join(format!("{hex}.img"));

    if dest.exists() {
        if let Ok(meta) = std::fs::metadata(&dest) {
            if meta.len() > 64 {
                if let Ok(img) = ImageReader::open(&dest)
                    .and_then(|r| r.with_guessed_format())
                    .map_err(anyhow::Error::from)
                    .and_then(|r| Ok(r.decode()?))
                {
                    return Some(img);
                }
            }
        }
    }

    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(6)))
        .build()
        .new_agent();
    let mut resp = agent
        .get(url)
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
        .ok()?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(10 * 1024 * 1024)
        .read_to_vec()
        .ok()?;
    if bytes.len() < 64 {
        return None;
    }

    let tmp = cache_dir.join(format!("{hex}.{}.tmp", uuid::Uuid::new_v4().simple()));
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &dest);
    }

    ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()
}

/// Center-crops square, downscales with SIMD Lanczos3 ONLY when larger than `target_size`
/// (never blurry-upscaling tiny covers), and swizzles RGBA -> BGRA for GPUI `RenderImage`.
pub fn resize_square_bgra_simd(img: &DynamicImage, target_size: u32) -> Result<RgbaImage> {
    let w = img.width();
    let h = img.height();
    let side = w.min(h).max(1);
    let square = if side > target_size {
        resize_square_simd(img, target_size)?.to_rgba8()
    } else {
        let x = (w.saturating_sub(side)) / 2;
        let y = (h.saturating_sub(side)) / 2;
        img.crop_imm(x, y, side, side).to_rgba8()
    };

    let mut out = square;
    let raw = out.as_mut();
    for px in raw.chunks_exact_mut(4) {
        px.swap(0, 2); // R <-> B for GPUI BGRA texture order
    }
    Ok(out)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_full_res_sibling_over_webp_thumb() {
        let dir = std::env::temp_dir().join(format!("lokal_art_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let webp = dir.join("t-abc123.webp");
        let jpg = dir.join("t-abc123.jpg");
        std::fs::write(&webp, vec![0u8; 100]).unwrap();
        std::fs::write(&jpg, vec![0u8; 5000]).unwrap();
        let resolved = resolve_high_res_artwork_path(webp.to_str().unwrap());
        assert_eq!(resolved, jpg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resize_square_bgra_simd_downscales_cleanly_and_swizzles_bgra() {
        // Pure red (R=255, G=0, B=0, A=255) -> in BGRA must be (0, 0, 255, 255)
        let src = DynamicImage::ImageRgba8(RgbaImage::from_pixel(1200, 900, image::Rgba([255, 0, 0, 255])));
        let out = resize_square_bgra_simd(&src, 384).unwrap();
        assert_eq!(out.dimensions(), (384, 384));
        let px = out.get_pixel(192, 192).0;
        assert_eq!(px, [0, 0, 255, 255]);

        // Small image must NOT be upscaled
        let tiny = DynamicImage::ImageRgba8(RgbaImage::from_pixel(150, 150, image::Rgba([0, 0, 255, 255])));
        let out_tiny = resize_square_bgra_simd(&tiny, 640).unwrap();
        assert_eq!(out_tiny.dimensions(), (150, 150));
        assert_eq!(out_tiny.get_pixel(75, 75).0, [255, 0, 0, 255]);
    }
}
