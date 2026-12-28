//! Read-only Spotify & YouTube Music playlist cache loader (reads Electron's
//! `%APPDATA%\lokal-music\{spotify,youtube}-playlists-v1.json` files directly
//! for instant 0ms startup, with `yt-dlp` fallback for uncached YouTube playlists).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderKind {
    Spotify,
    YouTube,
}

impl ProviderKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::YouTube => "YouTube Music",
        }
    }

    pub fn key_prefix(self) -> &'static str {
        match self {
            Self::Spotify => "spotify",
            Self::YouTube => "youtube",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderPlaylist {
    pub id: String,
    pub provider: ProviderKind,
    pub name: String,
    pub owner: String,
    pub thumbnail: Option<String>,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderPlaylistTrack {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: f64,
    pub artwork_url: Option<String>,
    pub video_id: Option<String>,
    pub spotify_uri: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ProviderPlaylistsSnapshot {
    pub spotify: Vec<ProviderPlaylist>,
    pub youtube: Vec<ProviderPlaylist>,
    /// Keyed by `"{spotify|youtube}:{playlist_id}"`.
    pub tracks: HashMap<String, Vec<ProviderPlaylistTrack>>,
}

/// Locate Electron's `%APPDATA%\lokal-music` root directory (parent of `data/`).
pub fn electron_profile_dir() -> Option<PathBuf> {
    let base = dirs::config_dir()?;
    let p = base.join("lokal-music");
    p.exists().then_some(p)
}

/// Load cached Spotify & YouTube Music playlists from Electron's JSON caches.
pub fn load_cached_provider_playlists(profile_dir: &Path) -> ProviderPlaylistsSnapshot {
    let mut snap = ProviderPlaylistsSnapshot::default();
    let sp_file = profile_dir.join("spotify-playlists-v1.json");
    if let Ok(raw) = std::fs::read_to_string(&sp_file) {
        parse_spotify_cache(&raw, &mut snap);
    }
    let yt_file = profile_dir.join("youtube-playlists-v1.json");
    if let Ok(raw) = std::fs::read_to_string(&yt_file) {
        parse_youtube_cache(&raw, &mut snap);
    }
    snap
}

pub fn parse_spotify_cache(raw: &str, snap: &mut ProviderPlaylistsSnapshot) {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return;
    };
    let Some(entries) = root.get("entries").and_then(|v| v.as_object()) else {
        return;
    };
    if let Some(arr) = entries
        .get("libraryPlaylists")
        .and_then(|e| e.get("value"))
        .and_then(|v| v.get("playlists"))
        .and_then(|v| v.as_array())
    {
        for item in arr {
            let id = str_field(item, "id");
            let name = str_field(item, "name");
            if id.is_empty() || name.is_empty() {
                continue;
            }
            snap.spotify.push(ProviderPlaylist {
                id,
                provider: ProviderKind::Spotify,
                name,
                owner: str_field(item, "owner"),
                thumbnail: opt_url(item, "thumbnail"),
                total: item.get("total").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            });
        }
    }

    for (key, entry) in entries {
        let pl_id = key
            .strip_prefix("libraryPlaylistComplete:spotify:playlist:")
            .or_else(|| key.strip_prefix("libraryPlaylist:spotify:playlist:"));
        let Some(pl_id) = pl_id else {
            continue;
        };
        let Some(tracks_arr) = entry
            .get("value")
            .and_then(|v| v.get("tracks"))
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        let tracks = parse_track_list(tracks_arr);
        if tracks.is_empty() {
            continue;
        }
        let cache_key = format!("spotify:{pl_id}");
        let is_complete = key.starts_with("libraryPlaylistComplete:");
        if is_complete || !snap.tracks.contains_key(&cache_key) {
            snap.tracks.insert(cache_key, tracks);
        }
    }
}

pub fn parse_youtube_cache(raw: &str, snap: &mut ProviderPlaylistsSnapshot) {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return;
    };
    let Some(entries) = root.get("entries").and_then(|v| v.as_object()) else {
        return;
    };
    if let Some(arr) = entries
        .get("libraryPlaylists")
        .and_then(|e| e.get("value"))
        .and_then(|v| v.get("playlists"))
        .and_then(|v| v.as_array())
    {
        for item in arr {
            let id = str_field(item, "id");
            let name = str_field(item, "title").if_empty_then(|| str_field(item, "name"));
            if id.is_empty() || name.is_empty() {
                continue;
            }
            snap.youtube.push(ProviderPlaylist {
                id,
                provider: ProviderKind::YouTube,
                name,
                owner: str_field(item, "author"),
                thumbnail: opt_url(item, "thumbnail"),
                total: item
                    .get("trackCount")
                    .and_then(|v| {
                        v.as_u64()
                            .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
                    })
                    .unwrap_or(0) as usize,
            });
        }
    }

    for (key, entry) in entries {
        let Some(pl_id) = key.strip_prefix("libraryPlaylist:") else {
            continue;
        };
        let Some(tracks_arr) = entry
            .get("value")
            .and_then(|v| v.get("tracks"))
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        let tracks = parse_track_list(tracks_arr);
        if !tracks.is_empty() {
            snap.tracks.insert(format!("youtube:{pl_id}"), tracks);
        }
    }
}

fn parse_track_list(arr: &[Value]) -> Vec<ProviderPlaylistTrack> {
    arr.iter()
        .filter_map(|item| {
            let title = str_field(item, "title");
            if title.is_empty() {
                return None;
            }
            let artist = str_field(item, "artist").if_empty_then(|| str_field(item, "author"));
            let album = str_field(item, "album");
            let duration_secs = item.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let artwork_url = opt_url(item, "artwork_url").or_else(|| opt_url(item, "thumbnail"));
            let video_id = item
                .get("videoId")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .filter(|s| !s.is_empty());
            let spotify_uri = item
                .get("spotifyUri")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .filter(|s| !s.is_empty());
            Some(ProviderPlaylistTrack {
                title,
                artist,
                album,
                duration_secs,
                artwork_url,
                video_id,
                spotify_uri,
            })
        })
        .collect()
}

/// Fetch YouTube Music playlist tracks via `yt-dlp --flat-playlist --dump-json`.
pub fn fetch_youtube_playlist_tracks(
    playlist_id: &str,
    cookies_path: Option<&Path>,
) -> anyhow::Result<Vec<ProviderPlaylistTrack>> {
    let url = format!("https://music.youtube.com/playlist?list={playlist_id}");
    let mut cmd = Command::new("yt-dlp");
    cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.args([
        "--flat-playlist",
        "--dump-json",
        "--no-warnings",
        "--skip-download",
        "--encoding",
        "utf-8",
    ]);
    if let Some(cp) = cookies_path {
        if cp.exists() {
            cmd.arg("--cookies").arg(cp);
        }
    }
    cmd.arg(&url);

    let out = cmd.output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("yt-dlp playlist fetch failed: {}", err.trim());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut tracks = Vec::new();
    for line in stdout.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let title = str_field(&v, "title");
        if title.is_empty() || title == "[Private video]" || title == "[Deleted video]" {
            continue;
        }
        let artist = str_field(&v, "uploader").if_empty_then(|| str_field(&v, "channel"));
        let duration_secs = v.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0);
        let vid = v
            .get("id")
            .and_then(|d| d.as_str())
            .map(str::to_string)
            .filter(|s| !s.is_empty());
        let artwork_url = vid
            .as_deref()
            .map(|id| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))
            .or_else(|| opt_url(&v, "thumbnail"));
        tracks.push(ProviderPlaylistTrack {
            title,
            artist,
            album: String::new(),
            duration_secs,
            artwork_url,
            video_id: vid,
            spotify_uri: None,
        });
    }
    Ok(tracks)
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn opt_url(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
        .map(str::to_string)
}

trait EmptyFallback {
    fn if_empty_then(self, f: impl FnOnce() -> String) -> String;
}
impl EmptyFallback for String {
    fn if_empty_then(self, f: impl FnOnce() -> String) -> String {
        if self.is_empty() { f() } else { self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_electron_spotify_and_youtube_playlist_caches() {
        let mut snap = ProviderPlaylistsSnapshot::default();
        let sp = r#"{
            "version": 1,
            "account": "abc",
            "entries": {
                "libraryPlaylists": {
                    "value": {
                        "playlists": [
                            {
                                "id": "2XcBxbRQ1TVw4etteJILJs",
                                "name": "All-Time Top Songs",
                                "owner": "cheyckit",
                                "thumbnail": "https://image-cdn-fa.spotifycdn.com/image/test",
                                "total": 42
                            }
                        ]
                    }
                },
                "libraryPlaylist:spotify:playlist:2XcBxbRQ1TVw4etteJILJs": {
                    "value": {
                        "title": "All-Time Top Songs",
                        "tracks": [
                            {
                                "title": "Return to Paradise",
                                "artist": "Shirley Horn",
                                "album": "Tarifa Groove",
                                "duration": 360.04,
                                "artwork_url": "https://i.scdn.co/image/test",
                                "spotifyUri": "spotify:track:123"
                            }
                        ]
                    }
                }
            }
        }"#;
        parse_spotify_cache(sp, &mut snap);
        assert_eq!(snap.spotify.len(), 1);
        assert_eq!(snap.spotify[0].name, "All-Time Top Songs");
        let t = snap.tracks.get("spotify:2XcBxbRQ1TVw4etteJILJs").unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].artist, "Shirley Horn");

        let yt = r#"{
            "version": 1,
            "account": "def",
            "entries": {
                "libraryPlaylists": {
                    "value": {
                        "playlists": [
                            {
                                "id": "LM",
                                "title": "Liked Music",
                                "author": "Auto playlist",
                                "trackCount": "",
                                "thumbnail": "https://www.gstatic.com/youtube/media/ytm/images/liked.png"
                            }
                        ]
                    }
                }
            }
        }"#;
        parse_youtube_cache(yt, &mut snap);
        assert_eq!(snap.youtube.len(), 1);
        assert_eq!(snap.youtube[0].id, "LM");
        assert_eq!(snap.youtube[0].name, "Liked Music");
    }
}
