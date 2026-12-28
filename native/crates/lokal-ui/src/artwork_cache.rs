//! HiDPI mip-matched GPU artwork cache for GPUI's `MipLevels: 1` D3D11 atlas.
//!
//! - Uses a bounded 4-thread worker pool (zero unbounded thread spawns while scrolling).
//! - Decodes full-resolution artwork via `lokal_core::artwork::load_best_artwork_image`
//!   (upgrades `150x150` `.webp` thumbs to sibling `.jpg`/`.png` or embedded FLAC art).
//! - Downscales via SIMD Lanczos3 to the matching HiDPI mip tier (`96 / 384 / 640 / 1024px`)
//!   and swizzles to BGRA so covers stay razor-sharp with zero aliasing/shimmering.
//! - Queues evicted `RenderImage`s for explicit `window.drop_image(...)` cleanup.

use gpui::{RenderImage, Window};
use image::Frame;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};

const MAX_ENTRIES: usize = 256;
const WORKER_COUNT: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MipTier {
    Tiny,
    Card,
    Hero,
    Full,
}

impl MipTier {
    #[inline]
    pub fn for_display_px(size_px: f32) -> Self {
        if size_px <= 48.0 {
            Self::Tiny
        } else if size_px <= 210.0 {
            Self::Card
        } else if size_px <= 360.0 {
            Self::Hero
        } else {
            Self::Full
        }
    }

    #[inline]
    pub fn tex_dim(self) -> u32 {
        match self {
            Self::Tiny => 96,
            Self::Card => 384,
            Self::Hero => 640,
            Self::Full => 1024,
        }
    }
}

struct BakeJob {
    key: String,
    artwork_path: Option<String>,
    audio_path: Option<String>,
    tex_dim: u32,
}

struct CacheState {
    entries: HashMap<String, Arc<RenderImage>>,
    order: Vec<String>,
    in_flight: HashSet<String>,
    pending_drops: Vec<Arc<RenderImage>>,
}

static CACHE: OnceLock<Mutex<CacheState>> = OnceLock::new();
static TX: OnceLock<Sender<BakeJob>> = OnceLock::new();
static READY_REV: AtomicU64 = AtomicU64::new(0);

fn cache() -> &'static Mutex<CacheState> {
    CACHE.get_or_init(|| {
        Mutex::new(CacheState {
            entries: HashMap::with_capacity(MAX_ENTRIES),
            order: Vec::with_capacity(MAX_ENTRIES),
            in_flight: HashSet::new(),
            pending_drops: Vec::new(),
        })
    })
}

fn sender() -> &'static Sender<BakeJob> {
    TX.get_or_init(|| {
        let (tx, rx): (Sender<BakeJob>, Receiver<BakeJob>) = mpsc::channel();
        let rx_shared = Arc::new(Mutex::new(rx));
        for worker_idx in 0..WORKER_COUNT {
            let rx_c = rx_shared.clone();
            let _ = std::thread::Builder::new()
                .name(format!("lokal-art-{worker_idx}"))
                .spawn(move || {
                    loop {
                        let job = {
                            let guard = rx_c.lock();
                            guard.recv()
                        };
                        let Ok(job) = job else { break };
                        let decoded = lokal_core::artwork::load_best_artwork_image(
                            job.artwork_path.as_deref(),
                            job.audio_path.as_deref(),
                            job.tex_dim,
                        )
                        .and_then(|img| {
                            lokal_core::artwork::resize_square_bgra_simd(&img, job.tex_dim).ok()
                        });

                        let mut guard = cache().lock();
                        guard.in_flight.remove(&job.key);
                        if let Some(bgra) = decoded {
                            let tex = Arc::new(RenderImage::new(vec![Frame::new(bgra)]));
                            guard.order.retain(|k| k != &job.key);
                            guard.order.push(job.key.clone());
                            if let Some(old) = guard.entries.insert(job.key, tex) {
                                guard.pending_drops.push(old);
                            }
                            while guard.order.len() > MAX_ENTRIES {
                                let evict_key = guard.order.remove(0);
                                if let Some(old) = guard.entries.remove(&evict_key) {
                                    guard.pending_drops.push(old);
                                }
                            }
                            READY_REV.fetch_add(1, Ordering::Release);
                        }
                    }
                });
        }
        tx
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

pub fn get_or_request(
    artwork_path: Option<&str>,
    audio_path: Option<&str>,
    size_px: f32,
) -> Option<Arc<RenderImage>> {
    let art = artwork_path.unwrap_or("");
    let aud = audio_path.unwrap_or("");
    if art.is_empty() && aud.is_empty() {
        return None;
    }
    let tier = MipTier::for_display_px(size_px);
    let tex_dim = tier.tex_dim();
    let key = format!("{tex_dim}|{art}|{aud}");

    let mut guard = cache().lock();
    if let Some(hit) = guard.entries.get(&key).cloned() {
        return Some(hit);
    }
    if guard.in_flight.contains(&key) {
        return None;
    }
    guard.in_flight.insert(key.clone());
    drop(guard);

    let _ = sender().send(BakeJob {
        key,
        artwork_path: (!art.is_empty()).then(|| art.to_string()),
        audio_path: (!aud.is_empty()).then(|| aud.to_string()),
        tex_dim,
    });
    None
}
