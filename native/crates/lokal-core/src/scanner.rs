use crate::artwork::resize_square_simd;
use crate::model::Track;
use anyhow::Result;
use chrono::Utc;
use jwalk::WalkDir;
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Accessor;
use rayon::prelude::*;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};
use uuid::Uuid;

const AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "mp3", "m4a", "mp4", "aac", "ogg", "oga", "opus", "wav", "wave", "aif", "aiff",
    "wv", "ape", "alac", "dsf", "dff", "wma",
];

#[derive(Debug, Default)]
pub struct ScanProgress {
    pub files_found: AtomicUsize,
    pub files_scanned: AtomicUsize,
    pub files_skipped: AtomicUsize,
    pub done: std::sync::atomic::AtomicBool,
}

#[derive(Debug, Clone)]
pub struct ScanResult {
    pub scanned: Vec<(Track, i64)>,
    pub skipped: usize,
    pub elapsed_ms: u64,
}

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lc = ext.to_ascii_lowercase();
            AUDIO_EXTENSIONS.contains(&lc.as_str())
        })
        .unwrap_or(false)
}

pub fn scan_folders(
    folders: &[PathBuf],
    artwork_dir: &Path,
    existing_mtimes: &HashMap<String, i64>,
    progress: Option<Arc<ScanProgress>>,
) -> Result<ScanResult> {
    let started = Instant::now();
    let _ = std::fs::create_dir_all(artwork_dir);

    let mut files = Vec::new();
    for folder in folders {
        if !folder.exists() {
            continue;
        }
        for entry in WalkDir::new(folder).skip_hidden(true).into_iter().flatten() {
            if entry.file_type().is_file() {
                let p = entry.path();
                if is_audio_file(&p) {
                    files.push(p);
                }
            }
        }
    }

    if let Some(ref p) = progress {
        p.files_found.store(files.len(), Ordering::Relaxed);
    }

    let skipped = AtomicUsize::new(0);

    let scanned: Vec<(Track, i64)> = files
        .par_iter()
        .filter_map(|path| {
            let path_str = path.to_string_lossy().into_owned();
            let mtime = std::fs::metadata(path)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);

            if let Some(&prev_mtime) = existing_mtimes.get(&path_str) {
                if prev_mtime == mtime && mtime > 0 {
                    skipped.fetch_add(1, Ordering::Relaxed);
                    if let Some(ref p) = progress {
                        p.files_skipped.fetch_add(1, Ordering::Relaxed);
                    }
                    return None;
                }
            }

            let track = read_track_metadata(path, artwork_dir).ok()?;
            if let Some(ref p) = progress {
                p.files_scanned.fetch_add(1, Ordering::Relaxed);
            }
            Some((track, mtime))
        })
        .collect();

    if let Some(ref p) = progress {
        p.done.store(true, Ordering::Release);
    }

    Ok(ScanResult {
        scanned,
        skipped: skipped.load(Ordering::Relaxed),
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

pub fn read_track_metadata(path: &Path, artwork_dir: &Path) -> Result<Track> {
    let tagged = Probe::open(path)?.guess_file_type()?.read()?;
    let props = tagged.properties();
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());

    let fallback_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown Track")
        .to_string();

    let title = tag
        .and_then(|t| t.title().map(|s| s.into_owned()))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_title);
    let artist = tag
        .and_then(|t| t.artist().map(|s| s.into_owned()))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Unknown Artist".to_string());
    let album = tag
        .and_then(|t| t.album().map(|s| s.into_owned()))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Unknown Album".to_string());
    let track_num = tag.and_then(|t| t.track());
    let disc_num = tag.and_then(|t| t.disk());
    let year = tag.and_then(|t| t.date().map(|d| d.year as i32));
    let genre = tag.and_then(|t| t.genre().map(|s| s.into_owned()));

    let duration_secs = props.duration().as_secs_f64();
    let bitrate_kbps = props.audio_bitrate().or_else(|| props.overall_bitrate());
    let sample_rate = props.sample_rate();
    let bit_depth = props.bit_depth().map(|b| b as u32);

    let (codec, lossless) = classify_filetype(tagged.file_type(), path);

    let artwork_path = tag
        .and_then(|t| t.pictures().first())
        .and_then(|pic| save_embedded_artwork(pic.data(), &album, &artist, artwork_dir))
        .or_else(|| find_folder_cover(path));

    let quality_tier = Track::classify_quality(
        Some(&codec),
        lossless,
        sample_rate,
        bit_depth,
        bitrate_kbps,
        false,
        None,
    );

    Ok(Track {
        id: Uuid::new_v4().to_string(),
        file_path: path.to_string_lossy().into_owned(),
        title,
        artist,
        album,
        album_artist: None,
        track_num,
        disc_num,
        year,
        genres: crate::db::parse_genres_field(genre.as_deref(), None),
        genre,
        duration_secs,
        artwork_path,
        bitrate_kbps,
        sample_rate,
        bit_depth,
        codec: Some(codec),
        lossless,
        atmos_verified: false,
        spectral_verdict: None,
        play_count: 0,
        liked: false,
        added_at: Utc::now().timestamp(),
        quality_tier,
    })
}

fn classify_filetype(ft: FileType, path: &Path) -> (String, bool) {
    match ft {
        FileType::Flac => ("FLAC".into(), true),
        FileType::Wav => ("WAV".into(), true),
        FileType::Aiff => ("AIFF".into(), true),
        FileType::WavPack => ("WavPack".into(), true),
        FileType::Ape => ("APE".into(), true),
        FileType::Mpeg => ("MP3".into(), false),
        FileType::Opus => ("Opus".into(), false),
        FileType::Vorbis => ("Vorbis".into(), false),
        FileType::Mp4 => {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "alac" {
                ("ALAC".into(), true)
            } else {
                ("AAC".into(), false)
            }
        }
        FileType::Aac => ("AAC".into(), false),
        _ => {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("AUDIO")
                .to_ascii_uppercase();
            let lossless = matches!(ext.as_str(), "FLAC" | "WAV" | "ALAC" | "AIFF" | "WV" | "DSF" | "DFF");
            (ext, lossless)
        }
    }
}

fn save_embedded_artwork(
    bytes: &[u8],
    album: &str,
    artist: &str,
    artwork_dir: &Path,
) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    album.to_ascii_lowercase().hash(&mut hasher);
    artist.to_ascii_lowercase().hash(&mut hasher);
    bytes.len().hash(&mut hasher);
    let filename = format!("art_{:016x}.png", hasher.finish());
    let dest = artwork_dir.join(filename);
    if dest.exists() {
        return Some(dest.to_string_lossy().into_owned());
    }
    let img = image::load_from_memory(bytes).ok()?;
    let normalized = if img.width() > 640 || img.height() > 640 {
        resize_square_simd(&img, 640).unwrap_or(img)
    } else {
        img
    };
    normalized.save(&dest).ok()?;
    Some(dest.to_string_lossy().into_owned())
}

fn find_folder_cover(audio_path: &Path) -> Option<String> {
    let dir = audio_path.parent()?;
    for name in [
        "cover.jpg",
        "cover.jpeg",
        "cover.png",
        "cover.webp",
        "folder.jpg",
        "folder.png",
        "front.jpg",
        "front.png",
        "album.jpg",
    ] {
        let candidate = dir.join(name);
        if candidate.exists() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}
