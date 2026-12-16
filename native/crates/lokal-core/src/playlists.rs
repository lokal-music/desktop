use crate::library::LibraryIndex;
use crate::model::{QualityTier, Track};
use anyhow::Result;
use chrono::Utc;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartPlaylistKind {
    TopPlayed,
    RecentlyAdded,
    HiResAndLossless,
    UnheardGems,
    LongTracks,
}

impl SmartPlaylistKind {
    pub const ALL: [Self; 5] = [
        Self::TopPlayed,
        Self::RecentlyAdded,
        Self::HiResAndLossless,
        Self::UnheardGems,
        Self::LongTracks,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::TopPlayed => "Top Played",
            Self::RecentlyAdded => "Recently Added (30d)",
            Self::HiResAndLossless => "Hi-Res & Lossless",
            Self::UnheardGems => "Unheard Gems",
            Self::LongTracks => "Extended Cuts (5+ min)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::TopPlayed => "Your most played songs, sorted by play count",
            Self::RecentlyAdded => "Tracks added to your library in the past 30 days",
            Self::HiResAndLossless => "All verified Hi-Res, Atmos, and CD-quality lossless files",
            Self::UnheardGems => "Library tracks with zero plays waiting to be discovered",
            Self::LongTracks => "Songs running 5 minutes or longer",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::TopPlayed => "★",
            Self::RecentlyAdded => "✦",
            Self::HiResAndLossless => "◈",
            Self::UnheardGems => "◌",
            Self::LongTracks => "◔",
        }
    }

    pub fn evaluate(self, library: &LibraryIndex) -> Vec<usize> {
        let now = Utc::now().timestamp();
        let thirty_days = now - 30 * 86_400;
        let mut out: Vec<usize> = match self {
            Self::TopPlayed => {
                let mut v: Vec<usize> = library
                    .tracks
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| (t.play_count > 0).then_some(i))
                    .collect();
                v.sort_by(|&a, &b| library.tracks[b].play_count.cmp(&library.tracks[a].play_count));
                v.truncate(100);
                v
            }
            Self::RecentlyAdded => {
                let mut v: Vec<usize> = library
                    .tracks
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| (t.added_at >= thirty_days).then_some(i))
                    .collect();
                v.sort_by(|&a, &b| library.tracks[b].added_at.cmp(&library.tracks[a].added_at));
                v
            }
            Self::HiResAndLossless => library
                .tracks
                .iter()
                .enumerate()
                .filter_map(|(i, t)| {
                    matches!(
                        t.quality_tier,
                        QualityTier::Atmos | QualityTier::HiRes | QualityTier::Lossless
                    )
                    .then_some(i)
                })
                .collect(),
            Self::UnheardGems => library
                .tracks
                .iter()
                .enumerate()
                .filter_map(|(i, t)| (t.play_count == 0).then_some(i))
                .collect(),
            Self::LongTracks => library
                .tracks
                .iter()
                .enumerate()
                .filter_map(|(i, t)| (t.duration_secs >= 300.0).then_some(i))
                .collect(),
        };
        if out.len() > 500 && self == Self::UnheardGems {
            out.truncate(500);
        }
        out
    }
}

/// Export a playlist of tracks into a standards-compliant Extended M3U8 file.
pub fn export_m3u8(dest: &Path, playlist_name: &str, tracks: &[&Track]) -> Result<usize> {
    let mut out = String::new();
    out.push_str("#EXTM3U\n");
    out.push_str(&format!("#PLAYLIST:{playlist_name}\n"));
    let mut count = 0usize;
    for t in tracks {
        if t.file_path.is_empty() {
            continue;
        }
        let secs = t.duration_secs.round() as i64;
        out.push_str(&format!("#EXTINF:{secs},{} - {}\n", t.artist, t.title));
        out.push_str(&t.file_path);
        out.push('\n');
        count += 1;
    }
    std::fs::write(dest, out)?;
    Ok(count)
}

/// Parse an M3U / M3U8 file and match entries against the current library (by exact path or filename).
pub fn import_m3u_matching(src: &Path, library: &LibraryIndex) -> Result<(String, Vec<String>)> {
    let raw = std::fs::read_to_string(src)?;
    let mut name = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported Playlist")
        .to_string();

    let mut by_path: HashMap<String, &str> = HashMap::with_capacity(library.tracks.len());
    let mut by_filename: HashMap<String, &str> = HashMap::with_capacity(library.tracks.len());
    for t in &library.tracks {
        let norm = t.file_path.replace('\\', "/").to_ascii_lowercase();
        by_path.insert(norm, &t.id);
        if let Some(fname) = Path::new(&t.file_path).file_name().and_then(|f| f.to_str()) {
            by_filename.entry(fname.to_ascii_lowercase()).or_insert(&t.id);
        }
    }

    let base_dir = src.parent().unwrap_or_else(|| Path::new("."));
    let mut matched_ids = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(pl_name) = trimmed.strip_prefix("#PLAYLIST:") {
            if !pl_name.trim().is_empty() {
                name = pl_name.trim().to_string();
            }
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        let candidate = trimmed.strip_prefix("file://").unwrap_or(trimmed);
        let candidate_path = if Path::new(candidate).is_absolute() {
            candidate.to_string()
        } else {
            base_dir.join(candidate).to_string_lossy().into_owned()
        };
        let norm = candidate_path.replace('\\', "/").to_ascii_lowercase();
        if let Some(&id) = by_path.get(&norm) {
            matched_ids.push(id.to_string());
            continue;
        }
        if let Some(fname) = Path::new(candidate).file_name().and_then(|f| f.to_str()) {
            if let Some(&id) = by_filename.get(&fname.to_ascii_lowercase()) {
                matched_ids.push(id.to_string());
            }
        }
    }

    Ok((name, matched_ids))
}
