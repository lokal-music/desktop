//! Persistent Discovery feeds: Last.fm, ListenBrainz, Spotify (sp_dc), and YouTube Music.
//! Cached indefinitely inside `LokalDb`'s `discovery_cache` table; refreshes only when empty
//! or when the user explicitly clicks Refresh.

use crate::catalogue::percent_encode;
use crate::db::LokalDb;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36";
const LOKAL_UA: &str = "Lokal/2.0 (https://lokal-music.github.io)";
const YTM_CLIENT_VERSION: &str = "1.20250901.03.00";
const SPOTIFY_HOME_HASH: &str = "5fb7da7a03ee2776c0670856609cb85a189a3cecc36cc160b91cde79063b9cf1";
const SPOTIFY_PLAYLIST_HASH: &str = "21ea11a6ac75a5f3e01fd365d29c18e0a4a8b7dc09f89bbb5d73910190c6acaf";
const SPOTIFY_LIBRARY_HASH: &str = "087278b20b743578a6262c2b0b4bcd20d879c503cc359a2285baf083ef944240";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiscoveryProvider {
    ListenBrainz,
    LastFm,
    Spotify,
    YouTube,
}

impl DiscoveryProvider {
    pub const ALL: [Self; 4] = [
        Self::ListenBrainz,
        Self::LastFm,
        Self::Spotify,
        Self::YouTube,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::ListenBrainz => "listenbrainz",
            Self::LastFm => "lastfm",
            Self::Spotify => "spotify",
            Self::YouTube => "youtube",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ListenBrainz => "ListenBrainz",
            Self::LastFm => "Last.fm",
            Self::Spotify => "Spotify",
            Self::YouTube => "YouTube",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryCredentials {
    pub listenbrainz_username: String,
    pub listenbrainz_token: String,
    pub lastfm_username: String,
    pub lastfm_api_key: String,
    pub spotify_sp_dc: String,
    pub ytm_cookies: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: i64,
    pub artwork_url: Option<String>,
    pub video_id: Option<String>,
    pub source_provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryShelf {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub artwork_url: Option<String>,
    pub tracks: Vec<DiscoveryTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryArtist {
    pub name: String,
    pub subtitle: String,
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryAlbum {
    pub title: String,
    pub artist: String,
    pub artwork_url: Option<String>,
    pub year: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryFeed {
    pub provider: String,
    pub username: String,
    pub mixes: Vec<DiscoveryShelf>,
    pub fresh_finds: Vec<DiscoveryTrack>,
    pub quick_picks: Vec<DiscoveryTrack>,
    pub artists: Vec<DiscoveryArtist>,
    pub albums: Vec<DiscoveryAlbum>,
    pub error: Option<String>,
}

impl DiscoveryFeed {
    pub fn empty(provider: &str, username: &str, error: Option<String>) -> Self {
        Self {
            provider: provider.to_string(),
            username: username.to_string(),
            mixes: Vec::new(),
            fresh_finds: Vec::new(),
            quick_picks: Vec::new(),
            artists: Vec::new(),
            albums: Vec::new(),
            error,
        }
    }

    pub fn has_content(&self) -> bool {
        !self.mixes.is_empty()
            || !self.fresh_finds.is_empty()
            || !self.quick_picks.is_empty()
            || !self.artists.is_empty()
            || !self.albums.is_empty()
    }
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .user_agent(LOKAL_UA)
        .http_status_as_error(false)
        .build()
        .new_agent()
}

fn browser_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(14)))
        .user_agent(BROWSER_UA)
        .http_status_as_error(false)
        .build()
        .new_agent()
}

fn sha1_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn norm_key(artist: &str, title: &str) -> String {
    let clean = |s: &str| -> String {
        s.to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect()
    };
    format!("{}|{}", clean(artist), clean(title))
}

pub fn load_cached_feed(db: &LokalDb, provider: DiscoveryProvider) -> Option<DiscoveryFeed> {
    let key = format!("discovery_feed_v1:{}", provider.key());
    let (raw, _) = db.get_cached_json("discovery", &key)?;
    let feed: DiscoveryFeed = serde_json::from_str(&raw).ok()?;
    if feed.error.is_none() && feed.has_content() {
        Some(feed)
    } else {
        None
    }
}

pub fn save_cached_feed(db: &LokalDb, provider: DiscoveryProvider, feed: &DiscoveryFeed) {
    if feed.error.is_none() && feed.has_content()
        && let Ok(raw) = serde_json::to_string(feed)
    {
        let key = format!("discovery_feed_v1:{}", provider.key());
        let _ = db.save_cached_json("discovery", &key, &raw);
    }
}

pub fn fetch_discovery_feed_network(
    provider: DiscoveryProvider,
    creds: &DiscoveryCredentials,
) -> DiscoveryFeed {
    match provider {
        DiscoveryProvider::ListenBrainz => fetch_listenbrainz(&creds.listenbrainz_username, &creds.listenbrainz_token),
        DiscoveryProvider::LastFm => fetch_lastfm(&creds.lastfm_username, &creds.lastfm_api_key),
        DiscoveryProvider::Spotify => fetch_spotify(&creds.spotify_sp_dc),
        DiscoveryProvider::YouTube => fetch_ytm(&creds.ytm_cookies),
    }
}

fn lb_get(url: &str, token: &str) -> Result<Value, String> {
    let mut req = http_agent().get(url).header("Accept", "application/json");
    if !token.is_empty() {
        req = req.header("Authorization", &format!("Token {token}"));
    }
    let mut resp = req.call().map_err(|e| format!("ListenBrainz request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("ListenBrainz returned HTTP {}", resp.status().as_u16()));
    }
    resp.body_mut().read_json().map_err(|e| format!("Invalid ListenBrainz JSON: {e}"))
}

fn fetch_listenbrainz(user: &str, token: &str) -> DiscoveryFeed {
    let user = user.trim();
    let token = token.trim();
    if user.is_empty() {
        return DiscoveryFeed::empty(
            "listenbrainz",
            "",
            Some("Add your ListenBrainz username in Settings → Integrations to load personalized mixes.".into()),
        );
    }
    let enc = percent_encode(user);
    let mut mixes = Vec::new();
    if let Ok(val) = lb_get(&format!("https://api.listenbrainz.org/1/user/{enc}/playlists/createdfor?count=12"), token)
        && let Some(arr) = val.get("playlists").and_then(|v| v.as_array())
    {
        for item in arr.iter().take(6) {
            let Some(pl) = item.get("playlist") else { continue };
            let title = pl.get("title").and_then(|v| v.as_str()).unwrap_or("ListenBrainz Mix").trim().to_string();
            let ident = pl.get("identifier").and_then(|v| v.as_str()).unwrap_or("");
            let mbid = ident.rsplit('/').next().unwrap_or("").trim();
            if mbid.is_empty() {
                continue;
            }
            let Ok(detail) = lb_get(&format!("https://api.listenbrainz.org/1/playlist/{mbid}"), token) else {
                continue;
            };
            let mut tracks = Vec::new();
            if let Some(tarr) = detail.pointer("/playlist/track").and_then(|v| v.as_array()) {
                for (i, t) in tarr.iter().enumerate() {
                    let tname = t.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
                    let artist = t.get("creator").and_then(|v| v.as_str()).unwrap_or("").trim();
                    if tname.is_empty() || artist.is_empty() {
                        continue;
                    }
                    tracks.push(DiscoveryTrack {
                        id: format!("lb:{mbid}:{i}"),
                        title: tname.to_string(),
                        artist: artist.to_string(),
                        album: t.get("album").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        duration_ms: t.get("duration").and_then(|v| v.as_i64()).unwrap_or(0),
                        artwork_url: None,
                        video_id: None,
                        source_provider: "listenbrainz".into(),
                    });
                }
            }
            if !tracks.is_empty() {
                mixes.push(DiscoveryShelf {
                    id: mbid.to_string(),
                    title,
                    subtitle: format!("{} tracks", tracks.len()),
                    artwork_url: None,
                    tracks,
                });
            }
        }
    }

    let mut quick_picks = Vec::new();
    if let Ok(val) = lb_get(&format!("https://api.listenbrainz.org/1/user/{enc}/listens?count=25"), token)
        && let Some(arr) = val.pointer("/payload/listens").and_then(|v| v.as_array())
    {
        let mut seen = HashSet::new();
        for (i, l) in arr.iter().enumerate() {
            let meta = l.get("track_metadata");
            let title = meta.and_then(|m| m.get("track_name")).and_then(|v| v.as_str()).unwrap_or("").trim();
            let artist = meta.and_then(|m| m.get("artist_name")).and_then(|v| v.as_str()).unwrap_or("").trim();
            if title.is_empty() || artist.is_empty() || !seen.insert(norm_key(artist, title)) {
                continue;
            }
            quick_picks.push(DiscoveryTrack {
                id: format!("lb:recent:{i}"),
                title: title.to_string(),
                artist: artist.to_string(),
                album: meta.and_then(|m| m.get("release_name")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
                duration_ms: 0,
                artwork_url: None,
                video_id: None,
                source_provider: "listenbrainz".into(),
            });
        }
    }

    let fresh_finds: Vec<DiscoveryTrack> = mixes.iter().flat_map(|m| m.tracks.iter().take(5).cloned()).take(20).collect();
    let err = if mixes.is_empty() && quick_picks.is_empty() {
        Some("No ListenBrainz discovery data found for this username.".into())
    } else {
        None
    };
    DiscoveryFeed {
        provider: "listenbrainz".into(),
        username: user.to_string(),
        mixes,
        fresh_finds,
        quick_picks,
        artists: Vec::new(),
        albums: Vec::new(),
        error: err,
    }
}

fn lfm_value_list(v: Option<&Value>) -> Vec<&Value> {
    match v {
        Some(Value::Array(arr)) => arr.iter().collect(),
        Some(obj @ Value::Object(_)) => vec![obj],
        _ => Vec::new(),
    }
}

fn lfm_get(params: &[(&str, &str)]) -> Result<Value, String> {
    let qs: String = params
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let url = format!("https://ws.audioscrobbler.com/2.0/?{qs}&format=json");
    let mut resp = http_agent().get(&url).call().map_err(|e| format!("Last.fm request failed: {e}"))?;
    let val: Value = resp.body_mut().read_json().map_err(|e| format!("Invalid Last.fm JSON: {e}"))?;
    if let Some(msg) = val.get("message").and_then(|v| v.as_str()) {
        return Err(msg.to_string());
    }
    Ok(val)
}

fn fetch_lastfm(user: &str, api_key: &str) -> DiscoveryFeed {
    let user = user.trim();
    let api_key = api_key.trim();
    if user.is_empty() || api_key.is_empty() {
        return DiscoveryFeed::empty(
            "lastfm",
            user,
            Some("Add your Last.fm username & API key in Settings → Integrations to load scrobble discovery.".into()),
        );
    }

    let mut quick_picks = Vec::new();
    let mut last_err = None;
    match lfm_get(&[("method", "user.getRecentTracks"), ("user", user), ("api_key", api_key), ("limit", "40")]) {
        Ok(val) => {
            let mut seen = HashSet::new();
            for (i, t) in lfm_value_list(val.pointer("/recenttracks/track")).into_iter().enumerate() {
                if t.pointer("/@attr/nowplaying").and_then(|v| v.as_str()) == Some("true") {
                    continue;
                }
                let title = t.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
                let artist = t.pointer("/artist/#text").or_else(|| t.pointer("/artist/name")).and_then(|v| v.as_str()).unwrap_or("").trim();
                if title.is_empty() || artist.is_empty() || !seen.insert(norm_key(artist, title)) {
                    continue;
                }
                quick_picks.push(DiscoveryTrack {
                    id: format!("lfm:qp:{i}"),
                    title: title.to_string(),
                    artist: artist.to_string(),
                    album: t.pointer("/album/#text").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    duration_ms: 0,
                    artwork_url: None,
                    video_id: None,
                    source_provider: "lastfm".into(),
                });
            }
        }
        Err(e) => last_err = Some(e),
    }

    let mut artists = Vec::new();
    if let Ok(val) = lfm_get(&[("method", "user.getTopArtists"), ("user", user), ("api_key", api_key), ("period", "1month"), ("limit", "15")]) {
        for a in lfm_value_list(val.pointer("/topartists/artist")) {
            let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            if !name.is_empty() {
                let plays = a.get("playcount").and_then(|v| v.as_str()).unwrap_or("0");
                artists.push(DiscoveryArtist {
                    name: name.to_string(),
                    subtitle: format!("{plays} scrobbles"),
                    artwork_url: None,
                });
            }
        }
    }

    let mut albums = Vec::new();
    if let Ok(val) = lfm_get(&[("method", "user.getTopAlbums"), ("user", user), ("api_key", api_key), ("period", "1month"), ("limit", "15")]) {
        for al in lfm_value_list(val.pointer("/topalbums/album")) {
            let title = al.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            let artist = al.pointer("/artist/name").and_then(|v| v.as_str()).unwrap_or("").trim();
            if !title.is_empty() && !artist.is_empty() {
                albums.push(DiscoveryAlbum {
                    title: title.to_string(),
                    artist: artist.to_string(),
                    artwork_url: None,
                    year: None,
                });
            }
        }
    }

    let err = if quick_picks.is_empty() && artists.is_empty() && albums.is_empty() {
        Some(last_err.unwrap_or_else(|| "No Last.fm scrobbles found for this account.".into()))
    } else {
        None
    };

    DiscoveryFeed {
        provider: "lastfm".into(),
        username: user.to_string(),
        mixes: Vec::new(),
        fresh_finds: Vec::new(),
        quick_picks,
        artists,
        albums,
        error: err,
    }
}

fn parse_cookie_map(raw: &str) -> (String, HashMap<String, String>) {
    let mut map = HashMap::new();
    if let Ok(arr) = serde_json::from_str::<Vec<Value>>(raw) {
        for c in arr {
            if let (Some(k), Some(v)) = (
                c.get("name").and_then(|x| x.as_str()),
                c.get("value").and_then(|x| x.as_str()),
            ) {
                map.insert(k.to_string(), v.to_string());
            }
        }
    } else {
        for part in raw.split(';') {
            if let Some((k, v)) = part.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    let header = map.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
    (header, map)
}

fn build_sapisid_auth(cookies: &HashMap<String, String>) -> Option<String> {
    let origin = "https://music.youtube.com";
    let ts = chrono::Utc::now().timestamp();
    let sapisid = cookies
        .get("SAPISID")
        .or_else(|| cookies.get("__Secure-3PAPISID"))
        .or_else(|| cookies.get("__Secure-1PAPISID"))?;
    let mut parts = vec![format!(
        "SAPISIDHASH {ts}_{}",
        sha1_hex(format!("{ts} {sapisid} {origin}").as_bytes())
    )];
    if let Some(p1) = cookies.get("__Secure-1PAPISID") {
        parts.push(format!(
            "SAPISID1PHASH {ts}_{}",
            sha1_hex(format!("{ts} {p1} {origin}").as_bytes())
        ));
    }
    if let Some(p3) = cookies.get("__Secure-3PAPISID") {
        parts.push(format!(
            "SAPISID3PHASH {ts}_{}",
            sha1_hex(format!("{ts} {p3} {origin}").as_bytes())
        ));
    }
    Some(parts.join(" "))
}

fn fetch_ytm(raw_cookies: &str) -> DiscoveryFeed {
    if raw_cookies.trim().is_empty() {
        return DiscoveryFeed::empty(
            "youtube",
            "",
            Some("Add your YouTube Music cookie header in Settings → Integrations to load Home mixes.".into()),
        );
    }
    let (cookie_header, cookie_map) = parse_cookie_map(raw_cookies);
    let Some(auth) = build_sapisid_auth(&cookie_map) else {
        return DiscoveryFeed::empty(
            "youtube",
            "YouTube Music",
            Some("YouTube Music cookies are missing SAPISID.".into()),
        );
    };
    let body = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": YTM_CLIENT_VERSION,
                "hl": "en",
                "gl": "US"
            }
        },
        "browseId": "FEmusic_home"
    });
    let Ok(mut resp) = browser_agent()
        .post("https://music.youtube.com/youtubei/v1/browse?prettyPrint=false")
        .header("Content-Type", "application/json")
        .header("Origin", "https://music.youtube.com")
        .header("X-YouTube-Client-Name", "67")
        .header("X-YouTube-Client-Version", YTM_CLIENT_VERSION)
        .header("Authorization", &auth)
        .header("Cookie", &cookie_header)
        .send_json(&body)
    else {
        return DiscoveryFeed::empty("youtube", "YouTube Music", Some("YouTube Music request failed.".into()));
    };
    let Ok(val) = resp.body_mut().read_json::<Value>() else {
        return DiscoveryFeed::empty("youtube", "YouTube Music", Some("Invalid YouTube Music JSON.".into()));
    };
    let mut mixes = Vec::new();
    let mut quick_picks = Vec::new();
    parse_ytm_home_value(&val, &mut mixes, &mut quick_picks);
    let err = if mixes.is_empty() && quick_picks.is_empty() {
        Some("YouTube Music returned no shelves — refresh your session cookies.".into())
    } else {
        None
    };
    DiscoveryFeed {
        provider: "youtube".into(),
        username: "YouTube Music".into(),
        mixes,
        fresh_finds: Vec::new(),
        quick_picks,
        artists: Vec::new(),
        albums: Vec::new(),
        error: err,
    }
}

fn extract_ytm_text(v: &Value) -> String {
    if let Some(runs) = v.get("runs").and_then(|r| r.as_array()) {
        return runs.iter().filter_map(|r| r.get("text").and_then(|t| t.as_str())).collect::<String>().trim().to_string();
    }
    v.get("simpleText").and_then(|s| s.as_str()).unwrap_or("").trim().to_string()
}

fn parse_ytm_home_value(node: &Value, shelves: &mut Vec<DiscoveryShelf>, quick: &mut Vec<DiscoveryTrack>) {
    match node {
        Value::Object(map) => {
            if let Some(carousel) = map.get("musicCarouselShelfRenderer") {
                let title = carousel
                    .pointer("/header/musicCarouselShelfBasicHeaderRenderer/title")
                    .map(extract_ytm_text)
                    .unwrap_or_default();
                let mut tracks = Vec::new();
                if let Some(contents) = carousel.get("contents").and_then(|c| c.as_array()) {
                    for item in contents {
                        if let Some(r) = item.get("musicResponsiveListItemRenderer") {
                            let vid = r.pointer("/playlistItemData/videoId").and_then(|v| v.as_str()).unwrap_or("");
                            let t = r.pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text").map(extract_ytm_text).unwrap_or_default();
                            let a = r.pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text").map(extract_ytm_text).unwrap_or_default();
                            if vid.len() == 11 && !t.is_empty() {
                                tracks.push(DiscoveryTrack {
                                    id: format!("ytm:{vid}"),
                                    title: t,
                                    artist: if a.is_empty() { "YouTube Music".into() } else { a },
                                    album: String::new(),
                                    duration_ms: 0,
                                    artwork_url: None,
                                    video_id: Some(vid.to_string()),
                                    source_provider: "youtube".into(),
                                });
                            }
                        }
                    }
                }
                if !title.is_empty() && !tracks.is_empty() {
                    if quick.is_empty() {
                        quick.extend(tracks.iter().take(12).cloned());
                    }
                    shelves.push(DiscoveryShelf {
                        id: format!("ytm_{}", shelves.len()),
                        title,
                        subtitle: format!("{} tracks", tracks.len()),
                        artwork_url: None,
                        tracks,
                    });
                    return;
                }
            }
            for v in map.values() {
                parse_ytm_home_value(v, shelves, quick);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                parse_ytm_home_value(v, shelves, quick);
            }
        }
        _ => {}
    }
}

fn spotify_pathfinder(op_name: &str, sha256: &str, variables: Value, access_token: &str) -> Result<Value, String> {
    let body = json!({
        "variables": variables,
        "operationName": op_name,
        "extensions": { "persistedQuery": { "version": 1, "sha256Hash": sha256 } }
    });
    let mut resp = browser_agent()
        .post("https://api-partner.spotify.com/pathfinder/v2/query")
        .header("Authorization", &format!("Bearer {access_token}"))
        .header("App-Platform", "WebPlayer")
        .header("Origin", "https://open.spotify.com")
        .header("Content-Type", "application/json")
        .send_json(&body)
        .map_err(|e| format!("Spotify Pathfinder error: {e}"))?;
    resp.body_mut().read_json().map_err(|e| format!("Invalid Spotify JSON: {e}"))
}

fn fetch_spotify(sp_dc: &str) -> DiscoveryFeed {
    let sp_dc = sp_dc.trim();
    if sp_dc.is_empty() {
        return DiscoveryFeed::empty(
            "spotify",
            "",
            Some("Add your Spotify sp_dc cookie in Settings → Integrations to load Made For You mixes & Canvas.".into()),
        );
    }
    let Ok(mut resp) = browser_agent()
        .get("https://open.spotify.com/get_access_token?reason=transport&productType=web_player")
        .header("Cookie", &format!("sp_dc={sp_dc}"))
        .header("App-Platform", "WebPlayer")
        .call()
    else {
        return DiscoveryFeed::empty("spotify", "Spotify", Some("Spotify token request failed.".into()));
    };
    let Ok(tok_json) = resp.body_mut().read_json::<Value>() else {
        return DiscoveryFeed::empty("spotify", "Spotify", Some("Invalid Spotify token response.".into()));
    };
    if tok_json.get("isAnonymous").and_then(|v| v.as_bool()) == Some(true) {
        return DiscoveryFeed::empty("spotify", "Spotify", Some("Spotify sp_dc cookie is expired or invalid.".into()));
    }
    let Some(token) = tok_json.get("accessToken").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
        return DiscoveryFeed::empty("spotify", "Spotify", Some("Spotify returned no access token.".into()));
    };

    let mut mixes = Vec::new();
    let mut quick_picks = Vec::new();
    if let Ok(home) = spotify_pathfinder(
        "home",
        SPOTIFY_HOME_HASH,
        json!({
            "homeEndUserIntegration": "INTEGRATION_WEB_PLAYER",
            "timeZone": "UTC",
            "sp_t": "",
            "facet": "",
            "sectionItemsLimit": 20,
            "includeHomeChapterVideoCards": false,
            "includeEpisodeContentRatingsV2": false
        }),
        token,
    ) && let Some(sections) = home.pointer("/data/home/sectionContainer/sections/items").and_then(|v| v.as_array())
    {
        let mut uris = Vec::new();
        let mut seen = HashSet::new();
        for sec in sections {
            if let Some(items) = sec.pointer("/sectionItems/items").and_then(|v| v.as_array()) {
                for item in items {
                    let Some(data) = item.pointer("/content/data") else { continue };
                    if data.get("__typename").and_then(|v| v.as_str()) != Some("Playlist") {
                        continue;
                    }
                    let uri = data.get("uri").and_then(|v| v.as_str()).unwrap_or("");
                    let name = data.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
                    if uri.is_empty() || name.is_empty() || !seen.insert(uri.to_string()) {
                        continue;
                    }
                    uris.push((uri.to_string(), name.to_string()));
                }
            }
        }
        for (uri, name) in uris.into_iter().take(12) {
            if let Ok(pval) = spotify_pathfinder(
                "fetchPlaylist",
                SPOTIFY_PLAYLIST_HASH,
                json!({ "uri": uri, "offset": 0, "limit": 50, "enableWatchFeedEntrypoint": false, "includeEpisodeContentRatingsV2": false }),
                token,
            ) && let Some(items) = pval.pointer("/data/playlistV2/content/items").and_then(|v| v.as_array())
            {
                let mut tracks = Vec::new();
                for (i, it) in items.iter().enumerate() {
                    let Some(td) = it.pointer("/itemV2/data") else { continue };
                    let title = td.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
                    let artist = td.pointer("/artists/items").and_then(|v| v.as_array()).map(|arr| {
                        arr.iter().filter_map(|a| a.pointer("/profile/name").and_then(|n| n.as_str())).collect::<Vec<_>>().join(", ")
                    }).unwrap_or_default();
                    if title.is_empty() || artist.is_empty() {
                        continue;
                    }
                    tracks.push(DiscoveryTrack {
                        id: format!("sp:{uri}:{i}"),
                        title: title.to_string(),
                        artist,
                        album: td.pointer("/albumOfTrack/name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        duration_ms: td.pointer("/trackDuration/totalMilliseconds").and_then(|v| v.as_i64()).unwrap_or(0),
                        artwork_url: None,
                        video_id: None,
                        source_provider: "spotify".into(),
                    });
                }
                if !tracks.is_empty() {
                    if quick_picks.is_empty() {
                        quick_picks.extend(tracks.iter().take(12).cloned());
                    }
                    mixes.push(DiscoveryShelf {
                        id: uri,
                        title: name,
                        subtitle: format!("{} tracks", tracks.len()),
                        artwork_url: None,
                        tracks,
                    });
                }
            }
        }
    }

    // Fetch first page of Liked Songs as an additional shelf
    if let Ok(lib) = spotify_pathfinder(
        "fetchLibraryTracks",
        SPOTIFY_LIBRARY_HASH,
        json!({ "offset": 0, "limit": 100 }),
        token,
    ) && let Some(items) = lib.pointer("/data/me/library/tracks/items").and_then(|v| v.as_array())
    {
        let mut liked = Vec::new();
        for (i, it) in items.iter().enumerate() {
            let Some(td) = it.pointer("/track/data") else { continue };
            let title = td.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            let artist = td.pointer("/artists/items").and_then(|v| v.as_array()).map(|arr| {
                arr.iter().filter_map(|a| a.pointer("/profile/name").and_then(|n| n.as_str())).collect::<Vec<_>>().join(", ")
            }).unwrap_or_default();
            if !title.is_empty() && !artist.is_empty() {
                liked.push(DiscoveryTrack {
                    id: format!("sp:liked:{i}"),
                    title: title.to_string(),
                    artist,
                    album: td.pointer("/albumOfTrack/name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    duration_ms: 0,
                    artwork_url: None,
                    video_id: None,
                    source_provider: "spotify".into(),
                });
            }
        }
        if !liked.is_empty() {
            mixes.push(DiscoveryShelf {
                id: "spotify_liked".into(),
                title: "Spotify Liked Songs".into(),
                subtitle: format!("{} tracks", liked.len()),
                artwork_url: None,
                tracks: liked,
            });
        }
    }

    let fresh_finds: Vec<DiscoveryTrack> = mixes.iter().flat_map(|m| m.tracks.iter().take(5).cloned()).take(24).collect();
    let err = if mixes.is_empty() && quick_picks.is_empty() {
        Some("Spotify returned no discovery shelves.".into())
    } else {
        None
    };
    DiscoveryFeed {
        provider: "spotify".into(),
        username: "Spotify".into(),
        mixes,
        fresh_finds,
        quick_picks,
        artists: Vec::new(),
        albums: Vec::new(),
        error: err,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_feed_persists_in_sqlite_cache() {
        let db = LokalDb::open_in_memory().unwrap();
        let feed = DiscoveryFeed {
            provider: "listenbrainz".into(),
            username: "tester".into(),
            mixes: vec![DiscoveryShelf {
                id: "mix-1".into(),
                title: "Daily Jams".into(),
                subtitle: "1 track".into(),
                artwork_url: None,
                tracks: vec![DiscoveryTrack {
                    id: "lb:1".into(),
                    title: "Night Drive".into(),
                    artist: "Kavinsky".into(),
                    album: "OutRun".into(),
                    duration_ms: 210_000,
                    artwork_url: None,
                    video_id: None,
                    source_provider: "listenbrainz".into(),
                }],
            }],
            fresh_finds: Vec::new(),
            quick_picks: Vec::new(),
            artists: Vec::new(),
            albums: Vec::new(),
            error: None,
        };
        save_cached_feed(&db, DiscoveryProvider::ListenBrainz, &feed);
        let loaded = load_cached_feed(&db, DiscoveryProvider::ListenBrainz).unwrap();
        assert_eq!(loaded.username, "tester");
        assert_eq!(loaded.mixes[0].title, "Daily Jams");
        assert_eq!(loaded.mixes[0].tracks[0].title, "Night Drive");
    }

    #[test]
    fn parses_ytm_cookie_and_sapisid_auth() {
        let (header, map) = parse_cookie_map("SAPISID=abc123; SID=xyz");
        assert!(header.contains("SAPISID=abc123"));
        let auth = build_sapisid_auth(&map).unwrap();
        assert!(auth.starts_with("SAPISIDHASH "));
    }
}
