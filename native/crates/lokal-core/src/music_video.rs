//! Official music video matcher, sync math, stream resolver & downloader
//! (1:1 port of Electron `musicVideo.js` & `musicVideoPlayback.js`).

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MusicVideoSegment {
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub end: Option<f64>,
    #[serde(default)]
    pub offset: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicVideoMeta {
    pub video_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub thumbnail: String,
    #[serde(default)]
    pub segments: Vec<MusicVideoSegment>,
    #[serde(default)]
    pub video_height: Option<u32>,
    #[serde(default)]
    pub check: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadedMusicVideo {
    pub video_id: String,
    pub height: u32,
    pub file_path: String,
    pub meta: MusicVideoMeta,
    pub downloaded_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedMusicVideo {
    pub track_id: String,
    pub added_at: i64,
    pub meta: MusicVideoMeta,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicVideoMatch {
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub duration_secs: f64,
    pub url: String,
    pub score: i32,
}

impl MusicVideoMatch {
    pub fn into_meta(self) -> MusicVideoMeta {
        MusicVideoMeta {
            thumbnail: format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", self.video_id),
            video_id: self.video_id,
            title: self.title,
            artist: self.channel,
            duration: self.duration_secs,
            segments: vec![MusicVideoSegment {
                start: 0.0,
                end: None,
                offset: 0.0,
            }],
            video_height: None,
            check: Some("search".into()),
        }
    }
}

/// 1:1 port of Electron `src/musicVideoPlayback.js::playbackVideoTime`.
/// Maps the authoritative audio clock (`song_secs`) through segment offsets and an optional
/// per-video user sync adjustment (`user_offset_secs`).
pub fn playback_video_time(
    song_secs: f64,
    segments: &[MusicVideoSegment],
    user_offset_secs: f64,
    video_duration: Option<f64>,
) -> Option<f64> {
    if !song_secs.is_finite() || song_secs < 0.0 {
        return None;
    }
    let raw = if segments.is_empty() {
        song_secs
    } else {
        let seg = segments
            .iter()
            .find(|s| song_secs >= s.start && s.end.map(|e| song_secs < e).unwrap_or(true))?;
        song_secs + seg.offset
    };
    let target = raw + user_offset_secs;
    if !target.is_finite() || target < 0.0 {
        return None;
    }
    if let Some(dur) = video_duration {
        if dur > 0.0 && target > dur - 0.05 {
            return None;
        }
    }
    Some(target)
}

/// Normalized track matcher against downloaded/saved music videos.
pub fn video_matches_track(meta: &MusicVideoMeta, track_title: &str, track_artist: &str) -> bool {
    let norm = |s: &str| -> String {
        s.to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == ' ')
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let vt = norm(&meta.title);
    let va = norm(&meta.artist);
    let tt = norm(track_title);
    let ta = norm(track_artist);
    if vt.is_empty() || tt.is_empty() {
        return false;
    }
    let title_ok = vt == tt || vt.contains(&tt) || tt.contains(&vt);
    let artist_ok = ta.is_empty() || va.is_empty() || va.contains(&ta) || ta.contains(&va);
    title_ok && artist_ok
}

const BLOCKLIST: &[&str] = &[
    "lyric video",
    "lyrics video",
    "official lyrics",
    "karaoke",
    "nightcore",
    "slowed",
    "reverb",
    "8d audio",
    "reaction",
    "cover by",
    "piano tutorial",
    "guitar tutorial",
    "instrumental",
    "sped up",
    "live at",
    "live from",
    "festival",
    "audio only",
    "visualizer",
];

fn hidden_command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn score_music_video_candidate(
    track_title: &str,
    track_artist: &str,
    track_duration: f64,
    cand_title: &str,
    cand_channel: &str,
    cand_duration: f64,
) -> i32 {
    let lt = cand_title.to_ascii_lowercase();
    let lc = cand_channel.to_ascii_lowercase();
    let qt = track_title.to_ascii_lowercase();
    let qa = track_artist.to_ascii_lowercase();

    for bad in BLOCKLIST {
        if lt.contains(bad) && !qt.contains(bad) {
            return -100;
        }
    }

    let mut score = 0i32;
    if lt.contains(&qt) {
        score += 10;
    } else {
        return -50;
    }
    if lt.contains(&qa) || lc.contains(&qa) {
        score += 8;
    }
    if lt.contains("official music video") || lt.contains("official video") {
        score += 12;
    } else if lt.contains("music video") {
        score += 8;
    }
    if lc.contains("vevo") || lc.contains("official") {
        score += 5;
    }
    if track_duration > 10.0 && cand_duration > 10.0 {
        let diff = (cand_duration - track_duration).abs();
        if diff <= 15.0 {
            score += 6;
        } else if diff <= 60.0 {
            score += 2;
        } else if diff > 240.0 {
            score -= 10;
        }
    }
    score
}

/// Finds the best official YouTube music video using `yt-dlp` flat search (no API key required).
pub fn find_official_music_video(
    title: &str,
    artist: &str,
    duration_secs: f64,
) -> Option<MusicVideoMatch> {
    let query = format!("ytsearch6:{artist} {title} official music video");
    let output = hidden_command("yt-dlp")
        .args([
            "--dump-json",
            "--flat-playlist",
            "--no-warnings",
            "--encoding",
            "utf-8",
            &query,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut best: Option<MusicVideoMatch> = None;

    for line in stdout.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(vid) = v.get("id").and_then(|x| x.as_str()) else {
            continue;
        };
        let ctitle = v.get("title").and_then(|x| x.as_str()).unwrap_or("");
        let cchan = v
            .get("channel")
            .or_else(|| v.get("uploader"))
            .and_then(|x| x.as_str())
            .unwrap_or("");
        let cdur = v.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let score = score_music_video_candidate(title, artist, duration_secs, ctitle, cchan, cdur);
        if score >= 14 {
            let m = MusicVideoMatch {
                video_id: vid.to_string(),
                title: ctitle.to_string(),
                channel: cchan.to_string(),
                duration_secs: cdur,
                url: format!("https://www.youtube.com/watch?v={vid}"),
                score,
            };
            if best.as_ref().map(|b| m.score > b.score).unwrap_or(true) {
                best = Some(m);
            }
        }
    }
    best
}

pub fn ffmpeg_available() -> bool {
    hidden_command("ffmpeg")
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Resolve a direct MP4/video-only stream URL for a YouTube video ID via `yt-dlp`.
pub fn resolve_video_stream_url(video_id: &str) -> Result<String> {
    let url = format!("https://www.youtube.com/watch?v={video_id}");
    let out = hidden_command("yt-dlp")
        .args([
            "--no-warnings",
            "--no-playlist",
            "--encoding",
            "utf-8",
            "-g",
            "-f",
            "bestvideo[height<=1080][ext=mp4]/bestvideo[height<=1080]/best[height<=1080]",
            &url,
        ])
        .output()
        .context("failed to execute yt-dlp")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("yt-dlp stream resolve failed: {}", stderr.trim()));
    }
    let first_url = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("http://") || l.starts_with("https://"))
        .map(str::to_string)
        .ok_or_else(|| anyhow!("yt-dlp returned no playable stream URL"))?;
    Ok(first_url)
}

fn sanitize_path_component(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => ' ',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "Unknown".to_string()
    } else {
        trimmed.chars().take(120).collect()
    }
}

/// UTF-8 safe download of a muted music video MP4 into `<dest_dir>/<artist>/<title> - <id> - 1080.mp4`.
pub fn download_music_video(meta: &MusicVideoMeta, dest_dir: &Path) -> Result<DownloadedMusicVideo> {
    let staging = dest_dir
        .join(".lokal-video-incoming")
        .join(format!("vid-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&staging).context("create video staging dir")?;
    let template = staging.join("video.%(ext)s");
    let url = format!("https://www.youtube.com/watch?v={}", meta.video_id);
    let status = hidden_command("yt-dlp")
        .args([
            "--no-warnings",
            "--no-playlist",
            "--encoding",
            "utf-8",
            "-f",
            "bestvideo[height<=1080][ext=mp4]/bestvideo[height<=1080]/best[height<=1080]",
            "--merge-output-format",
            "mp4",
            "-o",
            &template.to_string_lossy(),
            &url,
        ])
        .status()
        .context("failed to run yt-dlp video download")?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(anyhow!("yt-dlp video download exited with {status}"));
    }

    // Recover actual downloaded filename via OS UTF-16 directory listing (avoids cp1252 stdout corruption)
    let downloaded_file: PathBuf = std::fs::read_dir(&staging)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            let _ = std::fs::remove_dir_all(&staging);
            anyhow!("downloaded video file not found in staging directory")
        })?;

    let ext = downloaded_file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4");
    let height = meta.video_height.unwrap_or(1080);
    let artist_dir = dest_dir.join(sanitize_path_component(&meta.artist));
    std::fs::create_dir_all(&artist_dir).context("create video artist dir")?;
    let dest_name = format!(
        "{} - {} - {}.{}",
        sanitize_path_component(&meta.title),
        sanitize_path_component(&meta.video_id),
        height,
        ext
    );
    let final_path = artist_dir.join(dest_name);
    if std::fs::rename(&downloaded_file, &final_path).is_err() {
        std::fs::copy(&downloaded_file, &final_path).context("copy video to final path")?;
        let _ = std::fs::remove_file(&downloaded_file);
    }
    let _ = std::fs::remove_dir_all(&staging);

    let mut stored_meta = meta.clone();
    stored_meta.video_height = Some(height);
    Ok(DownloadedMusicVideo {
        video_id: meta.video_id.clone(),
        height,
        file_path: final_path.to_string_lossy().to_string(),
        meta: stored_meta,
        downloaded_at: chrono::Utc::now().timestamp_millis(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_official_video_and_blocks_lyric_or_nightcore() {
        let official = score_music_video_candidate(
            "Vamp Anthem",
            "Playboi Carti",
            124.0,
            "Playboi Carti - Vamp Anthem (Official Music Video)",
            "PlayboiCartiVEVO",
            128.0,
        );
        let lyric = score_music_video_candidate(
            "Vamp Anthem",
            "Playboi Carti",
            124.0,
            "Playboi Carti - Vamp Anthem (Lyric Video)",
            "RandomLyrics",
            124.0,
        );
        assert!(official >= 20);
        assert!(lyric < 0);
    }

    #[test]
    fn playback_video_time_matches_electron_segments_and_user_offset() {
        let segs = vec![
            MusicVideoSegment { start: 0.0, end: Some(30.0), offset: 12.5 },
            MusicVideoSegment { start: 30.0, end: Some(90.0), offset: 20.0 },
            MusicVideoSegment { start: 100.0, end: None, offset: 15.0 },
        ];
        assert_eq!(playback_video_time(10.0, &segs, 0.0, Some(180.0)), Some(22.5));
        assert_eq!(playback_video_time(45.0, &segs, 0.5, Some(180.0)), Some(65.5));
        // Gap between segments 90..100 returns None
        assert_eq!(playback_video_time(95.0, &segs, 0.0, Some(180.0)), None);
        // Beyond video duration returns None
        assert_eq!(playback_video_time(170.0, &segs, 0.0, Some(180.0)), None);
        // Empty segments falls back to 1:1 with user offset
        assert_eq!(playback_video_time(10.0, &[], -0.5, Some(60.0)), Some(9.5));
        assert_eq!(playback_video_time(0.2, &[], -0.5, Some(60.0)), None);
    }
}
