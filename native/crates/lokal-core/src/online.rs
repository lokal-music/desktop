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

pub const INCOMING_DIR_NAME: &str = ".lokal-download-incoming";

fn hidden_command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    // Force UTF-8 stdio on Python / yt-dlp so Windows redirected pipes never fall back to cp1252.
    cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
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
            "--encoding",
            "utf-8",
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
                    "--encoding",
                    "utf-8",
                    "--",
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
            let incoming_root = dest_dir.join(INCOMING_DIR_NAME);
            let staging_dir = incoming_root.join(format!("dl-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&staging_dir)?;
            let _cleanup = StagingCleanup {
                staging_dir: staging_dir.clone(),
                incoming_root: incoming_root.clone(),
                manifest_path: None,
            };
            let staged_path = staging_dir.join(format!("{safe_name}.{ext}"));

            let resp = http_agent()
                .get(&url)
                .header("User-Agent", "Lokal-Rust/2.0")
                .call()
                .context("failed to download addon audio stream")?;
            let mut reader = resp.into_body().into_reader();
            {
                let mut file = std::fs::File::create(&staged_path)?;
                std::io::copy(&mut reader, &mut file)?;
            }

            // Best-effort UTF-8 metadata tagging inside staging before moving to library
            let _ = crate::tagger::write_audio_tags(
                &staged_path,
                &crate::tagger::TagEdit {
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    album: track.album.clone(),
                    genre: None,
                    year: None,
                    track_num: None,
                },
            );

            let target = unique_dest_path(dest_dir, &safe_name, &ext);
            move_file_preserving_unicode(&staged_path, &target)?;
            Ok(target)
        }
        OnlineTrackKind::YtDlp { webpage_url } => download_url_ytdlp(webpage_url, dest_dir, format),
    }
}

struct StagingCleanup {
    staging_dir: PathBuf,
    incoming_root: PathBuf,
    manifest_path: Option<PathBuf>,
}

impl Drop for StagingCleanup {
    fn drop(&mut self) {
        if let Some(ref mp) = self.manifest_path {
            let _ = std::fs::remove_file(mp);
        }
        if self.staging_dir.exists() {
            let _ = std::fs::remove_dir_all(&self.staging_dir);
        }
        // Only succeeds when `.lokal-download-incoming` is completely empty.
        let _ = std::fs::remove_dir(&self.incoming_root);
    }
}

pub fn build_ytdlp_download_args(
    url: &str,
    staging_dir: &Path,
    manifest_path: &Path,
    format: DownloadFormat,
) -> Vec<String> {
    let template = staging_dir
        .join("%(artist,uploader)s - %(title)s.%(ext)s")
        .to_string_lossy()
        .into_owned();
    let manifest = manifest_path.to_string_lossy().into_owned();

    let mut args = vec![
        "-x".to_string(),
        "--embed-metadata".to_string(),
        "--embed-thumbnail".to_string(),
        "--no-warnings".to_string(),
        "--encoding".to_string(),
        "utf-8".to_string(),
        "--trim-filenames".to_string(),
        "180".to_string(),
        "--print-to-file".to_string(),
        "after_move:filepath".to_string(),
        manifest,
        "--print".to_string(),
        "after_move:filepath".to_string(),
        "-o".to_string(),
        template,
    ];
    if let Some(fmt) = format.yt_dlp_format() {
        args.push("--audio-format".to_string());
        args.push(fmt.to_string());
    }
    args.push("--".to_string());
    args.push(url.trim().to_string());
    args
}

fn collect_audio_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_audio_files_recursive(&p, out);
        } else if p.is_file() && crate::scanner::is_audio_file(&p) {
            out.push(p);
        }
    }
}

fn unique_dest_path(dest_dir: &Path, safe_stem: &str, ext: &str) -> PathBuf {
    let first = if ext.is_empty() {
        dest_dir.join(safe_stem)
    } else {
        dest_dir.join(format!("{safe_stem}.{ext}"))
    };
    if !first.exists() {
        return first;
    }
    for n in 2..=9999 {
        let candidate = if ext.is_empty() {
            dest_dir.join(format!("{safe_stem} ({n})"))
        } else {
            dest_dir.join(format!("{safe_stem} ({n}).{ext}"))
        };
        if !candidate.exists() {
            return candidate;
        }
    }
    let suffix = &uuid::Uuid::new_v4().to_string()[..8];
    if ext.is_empty() {
        dest_dir.join(format!("{safe_stem} ({suffix})"))
    } else {
        dest_dir.join(format!("{safe_stem} ({suffix}).{ext}"))
    }
}

fn move_file_preserving_unicode(src: &Path, dst: &Path) -> Result<()> {
    if std::fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    std::fs::copy(src, dst).with_context(|| {
        format!(
            "failed to move downloaded file from {} to {}",
            src.display(),
            dst.display()
        )
    })?;
    let _ = std::fs::remove_file(src);
    Ok(())
}

/// Discovers staged audio files via UTF-8 manifest, clean UTF-8 stdout, and authoritative
/// OS UTF-16 directory enumeration (`std::fs::read_dir`), then moves each into `dest_dir`
/// with Windows-safe Unicode filenames intact and removes the staging directory.
pub fn finalize_staged_downloads(
    staging_dir: &Path,
    manifest_path: &Path,
    stdout_bytes: &[u8],
    dest_dir: &Path,
) -> Result<PathBuf> {
    std::fs::create_dir_all(dest_dir)?;
    let mut found: Vec<PathBuf> = Vec::new();
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();

    let mut push_unique = |p: PathBuf| {
        if !p.is_file() || !crate::scanner::is_audio_file(&p) {
            return;
        }
        let key = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if seen.insert(key) {
            found.push(p);
        }
    };

    // 1. UTF-8 manifest written directly by yt-dlp `--print-to-file`
    if let Ok(manifest_text) = std::fs::read_to_string(manifest_path) {
        for line in manifest_text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                push_unique(PathBuf::from(trimmed));
            }
        }
    }

    // 2. Clean UTF-8 stdout (skip corrupted non-UTF-8 bytes so we never chase `` paths)
    if let Ok(stdout_text) = std::str::from_utf8(stdout_bytes) {
        for line in stdout_text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                push_unique(PathBuf::from(trimmed));
            }
        }
    }

    // 3. Authoritative OS UTF-16 recursive walk — completely immune to stdout/pipe codepages!
    let mut walked = Vec::new();
    collect_audio_files_recursive(staging_dir, &mut walked);
    for p in walked {
        push_unique(p);
    }

    if found.is_empty() {
        return Err(anyhow!(
            "yt-dlp finished but no audio file was found in staging directory"
        ));
    }

    let mut first_dest: Option<PathBuf> = None;
    for src in found {
        let stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("track");
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let safe_stem = sanitize_filename(stem);
        let dst = unique_dest_path(dest_dir, &safe_stem, &ext);
        move_file_preserving_unicode(&src, &dst)?;
        if first_dest.is_none() {
            first_dest = Some(dst);
        }
    }

    let _ = std::fs::remove_file(manifest_path);
    if staging_dir.exists() {
        let _ = std::fs::remove_dir_all(staging_dir);
    }
    if let Some(parent) = staging_dir.parent() {
        let _ = std::fs::remove_dir(parent);
    }

    first_dest.ok_or_else(|| anyhow!("no downloaded files moved"))
}

/// Download any pasted YouTube, SoundCloud, Bandcamp, or yt-dlp-supported URL into `dest_dir`.
pub fn download_url_ytdlp(url: &str, dest_dir: &Path, format: DownloadFormat) -> Result<PathBuf> {
    std::fs::create_dir_all(dest_dir)?;
    let incoming_root = dest_dir.join(INCOMING_DIR_NAME);
    let job_id = format!("dl-{}", uuid::Uuid::new_v4());
    let staging_dir = incoming_root.join(&job_id);
    let manifest_path = incoming_root.join(format!("{job_id}.paths.txt"));
    std::fs::create_dir_all(&staging_dir)?;

    let _cleanup = StagingCleanup {
        staging_dir: staging_dir.clone(),
        incoming_root,
        manifest_path: Some(manifest_path.clone()),
    };

    let args = build_ytdlp_download_args(url, &staging_dir, &manifest_path, format);
    let out = hidden_command("yt-dlp")
        .args(&args)
        .output()
        .context("yt-dlp is not installed on PATH")?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("Download failed: {}", err.trim()));
    }

    finalize_staged_downloads(&staging_dir, &manifest_path, &out.stdout, dest_dir)
}

fn is_windows_reserved_name(stem: &str) -> bool {
    let base = stem.split('.').next().unwrap_or(stem);
    matches!(
        base.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if (c as u32) < 0x20 || c == '\x7f' => '_',
            _ => c,
        })
        .take(120)
        .collect();
    let mut trimmed = cleaned
        .trim_matches(|c: char| c.is_whitespace() || c == '.')
        .to_string();
    if trimmed.is_empty() {
        return "track".to_string();
    }
    if is_windows_reserved_name(&trimmed) {
        trimmed.push('_');
    }
    trimmed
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_filename_preserves_unicode_and_guards_windows_edge_cases() {
        assert_eq!(sanitize_filename("VALGUR - Zapandú"), "VALGUR - Zapandú");
        assert_eq!(
            sanitize_filename("Máquinas Sin Dios (Re-versión)"),
            "Máquinas Sin Dios (Re-versión)"
        );
        assert_eq!(sanitize_filename("花になって - Be a flower"), "花になって - Be a flower");
        assert_eq!(sanitize_filename("a/b\\c:d*e?f\"g<h>i|j"), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(sanitize_filename("trailing dots...  "), "trailing dots");
        assert_eq!(sanitize_filename("CON"), "CON_");
        assert_eq!(sanitize_filename("nul"), "nul_");
        assert_eq!(sanitize_filename("   ...  "), "track");
        assert_eq!(sanitize_filename("line1\nline2\x07"), "line1_line2_");
    }

    #[test]
    fn ytdlp_args_force_utf8_and_manifest_file() {
        let staging = Path::new(r"F:\Music\.lokal-download-incoming\dl-123");
        let manifest = Path::new(r"F:\Music\.lokal-download-incoming\dl-123.paths.txt");
        let args = build_ytdlp_download_args("https://example.com/watch?v=abc", staging, manifest, DownloadFormat::Opus);
        assert!(args.windows(2).any(|w| w == ["--encoding", "utf-8"]));
        assert!(args.windows(2).any(|w| w == ["--print-to-file", "after_move:filepath"]));
        assert!(args.windows(2).any(|w| w == ["--audio-format", "opus"]));
        assert!(args.windows(2).any(|w| w == ["--", "https://example.com/watch?v=abc"]));
    }

    #[test]
    fn finalize_staged_downloads_recovers_accented_paths_even_with_corrupted_cp1252_stdout() {
        let base = std::env::temp_dir().join(format!("lokal_unicode_dl_{}", uuid::Uuid::new_v4()));
        let incoming = base.join(INCOMING_DIR_NAME);
        let staging = incoming.join("dl-test-unicode");
        let manifest = incoming.join("dl-test-unicode.paths.txt");

        let valgur_dir = staging.join("VALGUR").join("Zapandú");
        let camila_dir = staging.join("Camila Moreno").join("Máquinas Sin Dios");
        std::fs::create_dir_all(&valgur_dir).unwrap();
        std::fs::create_dir_all(&camila_dir).unwrap();

        let p1 = valgur_dir.join("El Pozo.opus");
        let p2 = camila_dir.join("Máquinas Sin Dios (Re-versión).opus");
        std::fs::write(&p1, b"fake-opus-1").unwrap();
        std::fs::write(&p2, b"fake-opus-2").unwrap();

        // Simulate Windows cp1252-corrupted stdout bytes (0xFA = ú, 0xE1 = á, 0xF3 = ó)
        let mut bad_stdout = Vec::new();
        bad_stdout.extend_from_slice(b"F:\\Ivan\\Music\\.lokal-download-incoming\\dl-1\\VALGUR\\Zapand\xfa\\El Pozo.opus\r\n");
        bad_stdout.extend_from_slice(b"F:\\Ivan\\Music\\.lokal-download-incoming\\dl-1\\Camila Moreno\\M\xe1quinas Sin Dios\\M\xe1quinas Sin Dios (Re-versi\xf3n).opus\r\n");

        let moved_first = finalize_staged_downloads(&staging, &manifest, &bad_stdout, &base)
            .expect("finalize must recover accented files via UTF-16 directory walk");
        assert!(moved_first.exists());

        let dest1 = base.join("El Pozo.opus");
        let dest2 = base.join("Máquinas Sin Dios (Re-versión).opus");
        assert!(dest1.exists(), "expected {} to exist", dest1.display());
        assert!(dest2.exists(), "expected {} to exist", dest2.display());
        assert!(!staging.exists(), "staging dir must be removed");
        assert!(!incoming.exists(), "empty .lokal-download-incoming dir must be removed");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn download_link_detection_and_global_normaliser_work() {
        assert_eq!(
            as_download_link("https://www.youtube.com/watch?v=dQw4w9WgXcQ").map(|d| d.platform),
            Some("YouTube")
        );
        assert_eq!(
            as_download_link("https://music.youtube.com/playlist?list=PL123").map(|d| d.platform),
            Some("YouTube Music")
        );
        assert_eq!(
            as_download_link("https://soundcloud.com/artist/track").map(|d| d.platform),
            Some("SoundCloud")
        );
        assert_eq!(
            as_download_link("https://open.spotify.com/track/abc").map(|d| d.platform),
            Some("Spotify")
        );
        assert!(as_download_link("daft punk discovery").is_none());

        let sample = serde_json::json!({
            "results": [
                {
                    "kind": "song",
                    "trackId": 123,
                    "trackName": "Voyager",
                    "artistName": "Daft Punk",
                    "collectionName": "Discovery",
                    "trackTimeMillis": 227000,
                    "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/100x100bb.jpg"
                }
            ]
        });
        let tracks = normalise_itunes_tracks(&sample);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].title, "Voyager");
        assert_eq!(
            tracks[0].artwork_url.as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/600x600bb.jpg")
        );
    }
}

// ---------------------------------------------------------------------------
// Global Catalogue Search & Download Link Detection (1:1 Electron parity)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct DetectedLink {
    pub url: String,
    pub platform: &'static str,
}

/// Detect whether the search box contains a pasted music URL eligible for direct download.
pub fn as_download_link(input: &str) -> Option<DetectedLink> {
    let trimmed = input.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return None;
    }
    let lc = trimmed.to_ascii_lowercase();
    let platform = if lc.contains("music.youtube.com") {
        "YouTube Music"
    } else if lc.contains("youtube.com") || lc.contains("youtu.be") {
        "YouTube"
    } else if lc.contains("soundcloud.com") {
        "SoundCloud"
    } else if lc.contains("open.spotify.com") {
        "Spotify"
    } else if lc.contains("music.apple.com") {
        "Apple Music"
    } else {
        "Audio Link"
    };
    Some(DetectedLink {
        url: trimmed.to_string(),
        platform,
    })
}

#[derive(Debug, Clone)]
pub struct GlobalTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: f64,
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GlobalAlbum {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artwork_url: Option<String>,
    pub track_count: usize,
    pub year: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct GlobalArtist {
    pub id: String,
    pub name: String,
    pub genre: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct GlobalCatalogueResult {
    pub tracks: Vec<GlobalTrack>,
    pub albums: Vec<GlobalAlbum>,
    pub artists: Vec<GlobalArtist>,
    pub notice: Option<String>,
}

fn global_search_cache(
) -> &'static parking_lot::Mutex<std::collections::HashMap<String, (std::time::Instant, GlobalCatalogueResult)>>
{
    static CACHE: std::sync::OnceLock<
        parking_lot::Mutex<std::collections::HashMap<String, (std::time::Instant, GlobalCatalogueResult)>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| parking_lot::Mutex::new(std::collections::HashMap::new()))
}

fn upgrade_itunes_art(v: &serde_json::Value) -> Option<String> {
    v.get("artworkUrl100")
        .or_else(|| v.get("artworkUrl60"))
        .and_then(|x| x.as_str())
        .filter(|s| s.starts_with("https://"))
        .map(|s| s.replace("100x100bb.", "600x600bb."))
}

pub fn normalise_itunes_tracks(data: &serde_json::Value) -> Vec<GlobalTrack> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let Some(arr) = data.get("results").and_then(|v| v.as_array()) else {
        return out;
    };
    for row in arr {
        if row.get("kind").and_then(|v| v.as_str()) != Some("song") {
            continue;
        }
        let Some(id) = row.get("trackId").map(|v| v.to_string()) else {
            continue;
        };
        let title = row
            .get("trackName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let artist = row
            .get("artistName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() || artist.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let album = row
            .get("collectionName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let duration_secs = row
            .get("trackTimeMillis")
            .and_then(|v| v.as_f64())
            .map(|ms| ms / 1000.0)
            .unwrap_or(0.0);
        out.push(GlobalTrack {
            id,
            title,
            artist,
            album,
            duration_secs,
            artwork_url: upgrade_itunes_art(row),
        });
    }
    out
}

fn normalise_itunes_albums(data: &serde_json::Value) -> Vec<GlobalAlbum> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let Some(arr) = data.get("results").and_then(|v| v.as_array()) else {
        return out;
    };
    for row in arr {
        let Some(id) = row.get("collectionId").map(|v| v.to_string()) else {
            continue;
        };
        let title = row
            .get("collectionName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let artist = row
            .get("artistName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() || artist.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let year = row
            .get("releaseDate")
            .and_then(|v| v.as_str())
            .and_then(|s| s.get(0..4))
            .and_then(|y| y.parse::<u32>().ok());
        out.push(GlobalAlbum {
            id,
            title,
            artist,
            artwork_url: upgrade_itunes_art(row),
            track_count: row.get("trackCount").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            year,
        });
    }
    out
}

fn normalise_itunes_artists(data: &serde_json::Value) -> Vec<GlobalArtist> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let Some(arr) = data.get("results").and_then(|v| v.as_array()) else {
        return out;
    };
    for row in arr {
        let Some(id) = row.get("artistId").map(|v| v.to_string()) else {
            continue;
        };
        let name = row
            .get("artistName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        out.push(GlobalArtist {
            id,
            name,
            genre: row
                .get("primaryGenreName")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        });
    }
    out
}

/// 1:1 port of `electron/online/globalCatalogue.js` (concurrent iTunes Search
/// for songs, albums & artists with 5-minute in-memory cache).
pub fn global_catalogue_search(
    query: &str,
    country: &str,
    limit: usize,
) -> Result<GlobalCatalogueResult> {
    let term = query.trim();
    if term.chars().count() < 2 {
        return Ok(GlobalCatalogueResult::default());
    }
    let cc = if country.len() == 2 && country.chars().all(|c| c.is_ascii_alphabetic()) {
        country.to_ascii_uppercase()
    } else {
        "US".to_string()
    };
    let key = format!("{}|{cc}|{limit}", term.to_ascii_lowercase());
    if let Some((at, cached)) = global_search_cache().lock().get(&key) {
        if at.elapsed() < std::time::Duration::from_secs(300) {
            return Ok(cached.clone());
        }
    }

    let encoded = url_encode(term);
    let fetch_entity = |entity: &'static str, lim: usize| -> Option<serde_json::Value> {
        let url = format!(
            "https://itunes.apple.com/search?term={encoded}&media=music&entity={entity}&country={cc}&limit={lim}"
        );
        let mut resp = http_agent()
            .get(&url)
            .header("Accept", "application/json")
            .header("User-Agent", "Lokal-Rust/2.0")
            .call()
            .ok()?;
        resp.body_mut().read_json::<serde_json::Value>().ok()
    };

    let (t_json, a_json, ar_json) = std::thread::scope(|s| {
        let jt = s.spawn(|| fetch_entity("song", limit.clamp(5, 50)));
        let ja = s.spawn(|| fetch_entity("album", 12));
        let jar = s.spawn(|| fetch_entity("musicArtist", 12));
        (
            jt.join().ok().flatten(),
            ja.join().ok().flatten(),
            jar.join().ok().flatten(),
        )
    });

    if t_json.is_none() && a_json.is_none() && ar_json.is_none() {
        return Err(anyhow!("Global catalogue unavailable. Try again."));
    }

    let res = GlobalCatalogueResult {
        tracks: t_json.as_ref().map(normalise_itunes_tracks).unwrap_or_default(),
        albums: a_json.as_ref().map(normalise_itunes_albums).unwrap_or_default(),
        artists: ar_json.as_ref().map(normalise_itunes_artists).unwrap_or_default(),
        notice: None,
    };

    let mut guard = global_search_cache().lock();
    if guard.len() > 80 {
        guard.clear();
    }
    guard.insert(key, (std::time::Instant::now(), res.clone()));
    Ok(res)
}
