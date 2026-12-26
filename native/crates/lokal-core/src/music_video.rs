//! Official music video matcher & player helper (adapted from Electron `musicVideo.js`).
//! Enforces strict official-video title/artist/duration matching and blocklist filtering.

use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicVideoMatch {
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub duration_secs: f64,
    pub url: String,
    pub score: i32,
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
}
