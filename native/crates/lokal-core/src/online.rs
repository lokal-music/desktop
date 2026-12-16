use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledAddon {
    pub id: String,
    pub name: String,
    pub version: String,
    pub base_url: String,
    pub manifest_url: String,
    pub icon: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnlineSource {
    All,
    YouTube,
    SoundCloud,
    Addons,
}

impl OnlineSource {
    pub const ALL: [Self; 4] = [Self::All, Self::YouTube, Self::SoundCloud, Self::Addons];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All Sources",
            Self::YouTube => "YouTube",
            Self::SoundCloud => "SoundCloud",
            Self::Addons => "Addons",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadFormat {
    Original,
    Flac,
    Mp3,
    Opus,
    M4a,
}

impl DownloadFormat {
    pub const ALL: [Self; 5] = [
        Self::Original,
        Self::Flac,
        Self::Mp3,
        Self::Opus,
        Self::M4a,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Flac => "FLAC",
            Self::Mp3 => "MP3",
            Self::Opus => "Opus",
            Self::M4a => "M4A",
        }
    }

    pub fn yt_dlp_format(self) -> Option<&'static str> {
        match self {
            Self::Original => None,
            Self::Flac => Some("flac"),
            Self::Mp3 => Some("mp3"),
            Self::Opus => Some("opus"),
            Self::M4a => Some("m4a"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct OnlineTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: f64,
    pub artwork_url: Option<String>,
    pub source_label: String,
    pub source_kind: OnlineTrackKind,
    pub quality_hint: Option<String>,
}

#[derive(Debug, Clone)]
pub enum OnlineTrackKind {
    YtDlp { webpage_url: String },
    Addon { base_url: String, track_id: String, inline_url: Option<String> },
}

#[derive(Debug, Clone)]
pub struct DownloadJob {
    pub id: String,
    pub title: String,
    pub source_label: String,
    pub status: DownloadStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadStatus {
    Downloading,
    Completed(String),
    Failed(String),
}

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

/// Detect whether `yt-dlp` is installed on PATH.
pub fn ytdlp_available() -> bool {
    hidden_command("yt-dlp")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(12)))
        .build()
        .new_agent()
}

#[derive(Debug, Deserialize)]
struct AddonManifest {
    id: String,
    name: String,
    version: Option<String>,
    icon: Option<String>,
}

/// Install / validate an Eclipse Music / Lokal protocol addon from its `manifest.json` URL.
pub fn fetch_addon_manifest(raw_url: &str) -> Result<InstalledAddon> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    let manifest_url = if trimmed.ends_with("/manifest.json") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/manifest.json")
    };
    let base_url = manifest_url
        .trim_end_matches("/manifest.json")
        .to_string();

    let mut resp = http_agent()
        .get(&manifest_url)
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
        .with_context(|| format!("failed to fetch addon manifest from {manifest_url}"))?;
    let m: AddonManifest = resp
        .body_mut()
        .read_json()
        .context("invalid addon manifest JSON")?;

    Ok(InstalledAddon {
        id: m.id,
        name: m.name,
        version: m.version.unwrap_or_else(|| "1.0.0".into()),
        base_url,
        manifest_url,
        icon: m.icon,
        enabled: true,
    })
}

#[derive(Debug, Deserialize)]
struct AddonSearchResp {
    tracks: Option<Vec<AddonTrackJson>>,
}

#[derive(Debug, Deserialize)]
struct AddonTrackJson {
    id: serde_json::Value,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    duration: Option<f64>,
    artwork: Option<String>,
    cover: Option<String>,
    quality: Option<String>,
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AddonStreamResp {
    url: Option<String>,
    format: Option<String>,
}

pub fn search_addons(query: &str, addons: &[InstalledAddon]) -> Vec<OnlineTrack> {
    let mut results = Vec::new();
    let agent = http_agent();
    let q = url_encode(query);

    for addon in addons.iter().filter(|a| a.enabled) {
        let url = format!("{}/search?q={q}", addon.base_url.trim_end_matches('/'));
        let Ok(mut resp) = agent
            .get(&url)
            .header("User-Agent", "Lokal-Rust/2.0")
            .call()
        else {
            continue;
        };
        let Ok(parsed) = resp.body_mut().read_json::<AddonSearchResp>() else {
            continue;
        };
        for item in parsed.tracks.unwrap_or_default().into_iter().take(15) {
            let tid = match item.id {
                serde_json::Value::String(s) => s,
                serde_json::Value::Number(n) => n.to_string(),
                _ => continue,
            };
            let title = item.title.unwrap_or_else(|| "Untitled".into());
            results.push(OnlineTrack {
                id: format!("addon:{}:{tid}", addon.id),
                title,
                artist: item.artist.unwrap_or_else(|| "Unknown Artist".into()),
                album: item.album.unwrap_or_else(|| addon.name.clone()),
                duration_secs: item.duration.unwrap_or(0.0),
                artwork_url: item.artwork.or(item.cover),
                source_label: addon.name.clone(),
                source_kind: OnlineTrackKind::Addon {
                    base_url: addon.base_url.clone(),
                    track_id: tid,
                    inline_url: item.url,
                },
                quality_hint: item.quality,
            });
        }
    }
    results
}

#[derive(Debug, Deserialize)]
struct YtDlpFlatEntry {
    id: Option<String>,
    title: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    duration: Option<f64>,
    webpage_url: Option<String>,
    url: Option<String>,
    thumbnail: Option<String>,
}

pub fn search_ytdlp(query: &str, prefix: &str, source_label: &str) -> Result<Vec<OnlineTrack>> {
    let search_expr = format!("{prefix}10:{query}");
    let out = hidden_command("yt-dlp")
        .args([
            "--flat-playlist",
            "--dump-json",
            "--no-warnings",
            "--skip-download",
            &search_expr,
        ])
        .output()
        .context("yt-dlp not found on PATH — install yt-dlp to search & stream online")?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("yt-dlp search failed: {}", stderr.trim()));
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut items = Vec::new();
    for line in stdout.lines() {
        let Ok(entry) = serde_json::from_str::<YtDlpFlatEntry>(line) else {
            continue;
        };
        let Some(title) = entry.title.filter(|t| !t.trim().is_empty()) else {
            continue;
        };
        let webpage_url = entry
            .webpage_url
            .or_else(|| {
                entry.url.map(|u| {
                    if u.starts_with("http") {
                        u
                    } else if prefix.starts_with("yt") {
                        format!("https://www.youtube.com/watch?v={u}")
                    } else {
                        u
                    }
                })
            })
            .unwrap_or_default();
        if webpage_url.is_empty() {
            continue;
        }
        items.push(OnlineTrack {
            id: entry.id.unwrap_or_else(|| webpage_url.clone()),
            title,
            artist: entry
                .uploader
                .or(entry.channel)
                .unwrap_or_else(|| source_label.to_string()),
            album: source_label.to_string(),
            duration_secs: entry.duration.unwrap_or(0.0),
            artwork_url: entry.thumbnail,
            source_label: source_label.to_string(),
            source_kind: OnlineTrackKind::YtDlp { webpage_url },
            quality_hint: Some("STREAM".into()),
        });
    }
    Ok(items)
}

/// Unified online search across Addons, YouTube, and SoundCloud.
pub fn search_online(
    query: &str,
    source: OnlineSource,
    addons: &[InstalledAddon],
) -> Result<Vec<OnlineTrack>> {
    let mut combined = Vec::new();

    if matches!(source, OnlineSource::All | OnlineSource::Addons) && !addons.is_empty() {
        combined.extend(search_addons(query, addons));
    }

    let has_ytdlp = ytdlp_available();
    if matches!(source, OnlineSource::All | OnlineSource::YouTube) {
        if has_ytdlp {
            if let Ok(yt) = search_ytdlp(query, "ytsearch", "YouTube") {
                combined.extend(yt);
            }
        } else if source == OnlineSource::YouTube {
            return Err(anyhow!("yt-dlp is not installed on PATH"));
        }
    }
    if matches!(source, OnlineSource::All | OnlineSource::SoundCloud) {
        if has_ytdlp {
            if let Ok(sc) = search_ytdlp(query, "scsearch", "SoundCloud") {
                combined.extend(sc);
            }
        } else if source == OnlineSource::SoundCloud {
            return Err(anyhow!("yt-dlp is not installed on PATH"));
        }
    }

    if combined.is_empty() && !has_ytdlp && addons.is_empty() {
        return Err(anyhow!(
            "Install yt-dlp on PATH or add an Eclipse/Lokal addon manifest in Settings → Addons"
        ));
    }

    Ok(combined)
}

/// Resolve a direct playable HTTP audio stream URL + optional codec hint for any OnlineTrack.
pub fn resolve_stream_url(track: &OnlineTrack) -> Result<(String, Option<String>)> {
    match &track.source_kind {
        OnlineTrackKind::Addon {
            base_url,
            track_id,
            inline_url,
        } => {
            if let Some(u) = inline_url.as_ref().filter(|u| u.starts_with("http")) {
                return Ok((u.clone(), None));
            }
            let url = format!(
                "{}/stream/{}",
                base_url.trim_end_matches('/'),
                url_encode(track_id)
            );
            let mut resp = http_agent()
                .get(&url)
                .header("User-Agent", "Lokal-Rust/2.0")
                .call()
                .with_context(|| format!("addon stream request failed: {url}"))?;
            let data: AddonStreamResp = resp.body_mut().read_json()?;
            let stream_url = data
                .url
                .filter(|u| u.starts_with("http"))
                .ok_or_else(|| anyhow!("addon returned no playable stream URL"))?;
            Ok((stream_url, data.format))
        }
        OnlineTrackKind::YtDlp { webpage_url } => {
            let out = hidden_command("yt-dlp")
                .args([
                    "-g",
                    "-f",
                    "bestaudio[ext=m4a]/bestaudio[ext=mp3]/bestaudio/best",
                    "--no-playlist",
                    "--no-warnings",
                    webpage_url,
                ])
                .output()
                .context("yt-dlp not found on PATH")?;
            if !out.status.success() {
                return Err(anyhow!(
                    "yt-dlp stream resolve failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
            let url = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if url.starts_with("http") {
                Ok((url, Some("m4a".into())))
            } else {
                Err(anyhow!("yt-dlp returned empty stream URL"))
            }
        }
    }
}

/// Download an online track or pasted URL into `dest_dir` (tagged + embedded artwork).
pub fn download_online_track(
    track: &OnlineTrack,
    dest_dir: &Path,
    format: DownloadFormat,
) -> Result<PathBuf> {
    std::fs::create_dir_all(dest_dir)?;
    match &track.source_kind {
        OnlineTrackKind::Addon { .. } => {
            let (url, fmt) = resolve_stream_url(track)?;
            let ext = fmt
                .as_deref()
                .map(|f| f.to_ascii_lowercase())
                .filter(|f| matches!(f.as_str(), "flac" | "mp3" | "m4a" | "ogg" | "opus" | "wav"))
                .unwrap_or_else(|| "flac".into());
            let safe_name = sanitize_filename(&format!("{} - {}", track.artist, track.title));
            let dest = dest_dir.join(format!("{safe_name}.{ext}"));
            let resp = http_agent()
                .get(&url)
                .header("User-Agent", "Lokal-Rust/2.0")
                .call()
                .context("failed to download addon audio stream")?;
            let mut reader = resp.into_body().into_reader();
            let mut file = std::fs::File::create(&dest)?;
            std::io::copy(&mut reader, &mut file)?;
            Ok(dest)
        }
        OnlineTrackKind::YtDlp { webpage_url } => download_url_ytdlp(webpage_url, dest_dir, format),
    }
}

/// Download any pasted YouTube, SoundCloud, Bandcamp, or yt-dlp-supported URL into `dest_dir`.
pub fn download_url_ytdlp(url: &str, dest_dir: &Path, format: DownloadFormat) -> Result<PathBuf> {
    std::fs::create_dir_all(dest_dir)?;
    let template = dest_dir
        .join("%(artist,uploader)s - %(title)s.%(ext)s")
        .to_string_lossy()
        .into_owned();

    let mut args = vec![
        "-x".to_string(),
        "--embed-metadata".to_string(),
        "--embed-thumbnail".to_string(),
        "--no-warnings".to_string(),
        "--print".to_string(),
        "after_move:filepath".to_string(),
        "-o".to_string(),
        template,
    ];
    if let Some(fmt) = format.yt_dlp_format() {
        args.push("--audio-format".to_string());
        args.push(fmt.to_string());
    }
    args.push(url.trim().to_string());

    let out = hidden_command("yt-dlp")
        .args(&args)
        .output()
        .context("yt-dlp is not installed on PATH")?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("Download failed: {}", err.trim()));
    }

    let last_line = String::from_utf8_lossy(&out.stdout)
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string();

    if !last_line.is_empty() && Path::new(&last_line).exists() {
        Ok(PathBuf::from(last_line))
    } else {
        Ok(dest_dir.to_path_buf())
    }
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .take(120)
        .collect::<String>()
        .trim()
        .to_string()
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
