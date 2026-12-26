//! Online music catalogue: Apple Music / iTunes / Deezer artist visuals,
//! discography, and multi-artist / single-to-parent-album resolution.
//! Ported from Lokal Mobile Native with `ureq 3.6` and `LokalDb` caching.

use crate::artist_split::split_artist_credits;
use crate::db::LokalDb;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const ITUNES_BASE: &str = "https://itunes.apple.com";
pub const CACHE_TTL_MS: i64 = 15 * 60 * 1000;
pub const VISUALS_TTL_MS: i64 = 6 * 60 * 60 * 1000;
const NEGATIVE_VISUALS_TTL_MS: i64 = 20 * 60 * 1000;

pub(crate) fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

fn http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(7)))
            .build()
            .new_agent()
    })
}

fn html_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(9)))
            .build()
            .new_agent()
    })
}

fn mem_cache() -> &'static Mutex<HashMap<String, (i64, String)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (i64, String)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn read_mem_cached(key: &str, ttl_ms: i64) -> Option<String> {
    let now = Utc::now().timestamp_millis();
    let map = mem_cache().lock().ok()?;
    let (ts, val) = map.get(key)?;
    if now - *ts <= ttl_ms {
        Some(val.clone())
    } else {
        None
    }
}

fn write_mem_cached(key: &str, val: String) {
    if let Ok(mut map) = mem_cache().lock() {
        if map.len() > 256 {
            map.clear();
        }
        map.insert(key.to_string(), (Utc::now().timestamp_millis(), val));
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppleArtistVisuals {
    pub artist_id: String,
    pub hero_url: Option<String>,
    pub logo_url: Option<String>,
    pub logo_aspect: f64,
    pub motion_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlineCatalogueTrack {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: i64,
    pub artwork_url: String,
    pub track_number: Option<i32>,
    pub disc_number: Option<i32>,
    pub preview_url: Option<String>,
    pub itunes_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlineCatalogueAlbum {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artwork_url: String,
    pub release_date: Option<String>,
    pub year: Option<i32>,
    pub track_count: Option<i32>,
    pub kind: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlineArtistPage {
    pub artist: String,
    pub artist_id: Option<String>,
    pub hero_url: Option<String>,
    pub logo_url: Option<String>,
    pub logo_aspect: f64,
    pub motion_url: Option<String>,
    pub biography: Option<String>,
    pub url: String,
    pub top_songs: Vec<OnlineCatalogueTrack>,
    pub albums: Vec<OnlineCatalogueAlbum>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlineAlbumPage {
    pub title: String,
    pub artist: String,
    pub collection_id: Option<String>,
    pub artwork_url: String,
    pub release_date: Option<String>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub copyright: Option<String>,
    pub url: String,
    pub tracks: Vec<OnlineCatalogueTrack>,
    pub more_by_artist: Vec<OnlineCatalogueAlbum>,
}

pub fn normalize_key(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

pub fn classify_release_kind(title: &str, track_count: Option<i32>, is_feature: bool) -> &'static str {
    if is_feature {
        return "feature";
    }
    let lower = title.to_lowercase();
    let padded = format!(" {lower} ");
    if padded.contains(" ep ")
        || lower.ends_with(" - ep")
        || lower.contains("(ep)")
        || lower.contains("extended play")
    {
        return "ep";
    }
    if padded.contains(" single ") || lower.ends_with(" - single") || lower.contains("(single)") {
        return "single";
    }
    if lower.contains("compilation") || lower.contains("greatest hits") || lower.contains("best of")
    {
        return "compilation";
    }
    if lower.contains("(live")
        || lower.contains("- live")
        || lower.contains("live at ")
        || lower.contains("live in ")
    {
        return "live";
    }
    match track_count {
        Some(1) => "single",
        Some(n) if (2..=6).contains(&n) => "ep",
        _ => "album",
    }
}

fn upscale_itunes_art(url: &str, size: u32) -> String {
    if url.is_empty() {
        return String::new();
    }
    if let Some(pos) = url.rfind('/') {
        let tail = &url[pos + 1..];
        if tail.contains("bb.") && tail.contains('x') {
            return format!("{}/{}x{}bb.jpg", &url[..pos], size, size);
        }
    }
    url.to_string()
}

fn parse_year(date: Option<&str>) -> Option<i32> {
    let d = date?.trim();
    if d.len() >= 4 {
        d[..4].parse::<i32>().ok().filter(|y| (1900..=2100).contains(y))
    } else {
        None
    }
}

fn safe_https(url: Option<&Value>) -> Option<String> {
    let s = url?.as_str()?.trim();
    if s.starts_with("https://") && s.len() > 10 {
        Some(s.to_string())
    } else {
        None
    }
}

pub fn parse_apple_artist_visuals(html: &str) -> Option<AppleArtistVisuals> {
    let marker = "id=\"serialized-server-data\"";
    let start_idx = html.find(marker)?;
    let tag_end = html[start_idx..].find('>')? + start_idx + 1;
    let script_end = html[tag_end..].find("</script>")? + tag_end;
    let json_text = html[tag_end..script_end].trim();
    let data: Value = serde_json::from_str(json_text).ok()?;

    fn find_header<'a>(node: &'a Value, depth: usize) -> Option<&'a serde_json::Map<String, Value>> {
        if depth > 32 {
            return None;
        }
        match node {
            Value::Object(map) => {
                if map.contains_key("artistLogo")
                    && (map.contains_key("artwork") || map.contains_key("colorBackdropArtwork"))
                {
                    return Some(map);
                }
                for v in map.values() {
                    if let Some(found) = find_header(v, depth + 1) {
                        return Some(found);
                    }
                }
                None
            }
            Value::Array(arr) => {
                for v in arr {
                    if let Some(found) = find_header(v, depth + 1) {
                        return Some(found);
                    }
                }
                None
            }
            _ => None,
        }
    }

    let header = find_header(&data, 0)?;
    fn dict(val: Option<&Value>) -> Option<&serde_json::Map<String, Value>> {
        val?.as_object()?.get("dictionary")?.as_object()
    }
    let build_asset = |asset: Option<&serde_json::Map<String, Value>>, width: u32, fmt: &str| -> Option<String> {
        let a = asset?;
        let template = a.get("url")?.as_str()?;
        let sw = a.get("width")?.as_f64()?;
        let sh = a.get("height")?.as_f64()?;
        if !template.contains("{w}") || sw <= 0.0 || sh <= 0.0 {
            return None;
        }
        let height = ((width as f64) * sh / sw).round().clamp(1.0, 4000.0) as u32;
        let built = template
            .replace("{w}", &width.to_string())
            .replace("{h}", &height.to_string())
            .replace("{c}", "bb")
            .replace("{f}", fmt);
        if built.starts_with("https://") {
            Some(built)
        } else {
            None
        }
    };

    let hero = dict(header.get("artwork").or_else(|| header.get("colorBackdropArtwork")));
    let hero_url = build_asset(hero, 1200, "jpg");
    let logo = dict(header.get("artistLogo"));
    let logo_url = build_asset(logo, 1000, "png");
    let lw = logo.and_then(|l| l.get("width")).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let lh = logo.and_then(|l| l.get("height")).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let logo_aspect = if lw > 0.0 && lh > 0.0 {
        (lw / lh).clamp(0.4, 6.0)
    } else {
        1.0
    };
    let video_art = dict(header.get("videoArtwork"))
        .or_else(|| header.get("videoArtwork").and_then(|v| v.as_object()))
        .or_else(|| dict(header.get("editorialVideo")))
        .or_else(|| header.get("editorialVideo").and_then(|v| v.as_object()));
    let motion_url = video_art.and_then(|v| {
        for key in [
            "motionArtistSquare1x1",
            "motionArtistWide16x9",
            "motionArtistFullscreen16x9",
            "motionArtistTall",
            "motionDetailSquare",
            "motionSquareVideo1x1",
        ] {
            if let Some(u) = v.get(key).and_then(|s| safe_https(s.get("video"))) {
                return Some(u);
            }
        }
        v.values().find_map(|s| safe_https(s.get("video")))
    });

    if hero_url.is_none() && logo_url.is_none() {
        return None;
    }

    Some(AppleArtistVisuals {
        artist_id: String::new(),
        hero_url,
        logo_url,
        logo_aspect,
        motion_url,
    })
}

fn get_json(url: &str) -> Result<Value, String> {
    let mut resp = http_agent()
        .get(url)
        .header("Accept", "application/json")
        .header(
            "User-Agent",
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15",
        )
        .call()
        .map_err(|e| format!("iTunes request failed: {e}"))?;
    resp.body_mut()
        .read_json()
        .map_err(|e| format!("iTunes JSON error: {e}"))
}

fn resolve_itunes_artist(artist_name: &str) -> Result<Option<(String, String, String)>, String> {
    let url = format!(
        "{ITUNES_BASE}/search?term={}&entity=musicArtist&limit=10",
        percent_encode(artist_name)
    );
    let data = get_json(&url)?;
    let target = normalize_key(artist_name);
    let results = data
        .get("results")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for item in &results {
        let name = item.get("artistName").and_then(|v| v.as_str()).unwrap_or("");
        if normalize_key(name) == target {
            let id = item
                .get("artistId")
                .and_then(|v| v.as_i64())
                .map(|v| v.to_string())
                .unwrap_or_default();
            if !id.is_empty() {
                let link = item
                    .get("artistLinkUrl")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                return Ok(Some((id, name.to_string(), link)));
            }
        }
    }
    Ok(results.first().and_then(|item| {
        let id = item.get("artistId")?.as_i64()?.to_string();
        let name = item.get("artistName")?.as_str()?.to_string();
        let link = item
            .get("artistLinkUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if normalize_key(&name).contains(&target) || target.contains(&normalize_key(&name)) {
            Some((id, name, link))
        } else {
            None
        }
    }))
}

fn lookup_artist_items(artist_id: &str, entity: &str, limit: usize) -> Vec<Value> {
    let url = format!("{ITUNES_BASE}/lookup?id={artist_id}&entity={entity}&limit={limit}");
    get_json(&url)
        .ok()
        .and_then(|v| v.get("results").and_then(|r| r.as_array()).cloned())
        .unwrap_or_default()
}

fn read_cached<T: for<'de> Deserialize<'de>>(db: &LokalDb, key: &str, ttl_ms: i64) -> Option<T> {
    let (raw, updated_secs) = db.get_cached_json("discovery", key)?;
    let age_ms = (Utc::now().timestamp() - updated_secs).max(0) * 1000;
    if age_ms > ttl_ms {
        return None;
    }
    serde_json::from_str(&raw).ok()
}

fn write_cached<T: Serialize>(db: &LokalDb, key: &str, data: &T) {
    if let Ok(raw) = serde_json::to_string(data) {
        let _ = db.save_cached_json("discovery", key, &raw);
    }
}

fn fetch_apple_visuals_html_network(artist_id: &str, page_url: &str) -> Option<AppleArtistVisuals> {
    let neg_key = format!("apple_visuals_miss:{artist_id}");
    if read_mem_cached(&neg_key, NEGATIVE_VISUALS_TTL_MS).is_some() {
        return None;
    }
    let hit_key = format!("apple_visuals_hit:{artist_id}");
    if let Some(raw) = read_mem_cached(&hit_key, VISUALS_TTL_MS) {
        if let Ok(vis) = serde_json::from_str::<AppleArtistVisuals>(&raw) {
            return Some(vis);
        }
    }
    let url = if page_url.starts_with("https://music.apple.com/") {
        page_url.to_string()
    } else {
        format!("https://music.apple.com/us/artist/{artist_id}")
    };
    let html = html_agent()
        .get(&url)
        .header(
            "User-Agent",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15",
        )
        .header("Accept", "text/html,application/xhtml+xml")
        .call()
        .ok()
        .and_then(|mut r| r.body_mut().read_to_string().ok())
        .unwrap_or_default();

    let Some(mut visuals) = parse_apple_artist_visuals(&html) else {
        write_mem_cached(&neg_key, String::new());
        return None;
    };
    visuals.artist_id = artist_id.to_string();
    if let Ok(s) = serde_json::to_string(&visuals) {
        write_mem_cached(&hit_key, s);
    }
    Some(visuals)
}

fn fetch_lastfm_bio(api_key: Option<&str>, artist_name: &str) -> Option<String> {
    let api_key = api_key.filter(|s| !s.trim().is_empty())?;
    let url = format!(
        "https://ws.audioscrobbler.com/2.0/?method=artist.getinfo&artist={}&api_key={}&format=json",
        percent_encode(artist_name),
        percent_encode(api_key.trim())
    );
    let data = get_json(&url).ok()?;
    let summary = data
        .get("artist")?
        .get("bio")?
        .get("summary")?
        .as_str()?
        .trim();
    if summary.is_empty() {
        return None;
    }
    let cleaned = if let Some(idx) = summary.find("<a ") {
        summary[..idx].trim()
    } else {
        summary
    };
    if cleaned.is_empty() { None } else { Some(cleaned.to_string()) }
}

pub fn fetch_online_artist_page_network(
    artist_name: &str,
    apple_artist_id: Option<&str>,
    lastfm_api_key: Option<&str>,
) -> Result<OnlineArtistPage, String> {
    let key_norm = normalize_key(artist_name);
    if key_norm.is_empty() {
        return Err("Artist name is required.".to_string());
    }

    let resolved = if let Some(id) = apple_artist_id.filter(|s| !s.trim().is_empty()) {
        Some((
            id.trim().to_string(),
            artist_name.to_string(),
            format!("https://music.apple.com/us/artist/{}", id.trim()),
        ))
    } else {
        resolve_itunes_artist(artist_name)?
    };

    let (artist_id, page_url) = match resolved {
        Some((id, _n, link)) => (
            Some(id.clone()),
            if link.starts_with("https://") {
                link
            } else {
                format!("https://music.apple.com/us/artist/{id}")
            },
        ),
        None => (None, String::new()),
    };

    let (raw_songs, raw_albums, visuals, biography) = std::thread::scope(|s| {
        let bio_h = s.spawn(|| fetch_lastfm_bio(lastfm_api_key, artist_name));
        let (songs_res, albums_res, vis_res) = if let Some(ref id) = artist_id {
            let s_h = s.spawn(|| lookup_artist_items(id, "song", 25));
            let a_h = s.spawn(|| lookup_artist_items(id, "album", 100));
            let v_h = s.spawn(|| fetch_apple_visuals_html_network(id, &page_url));
            (
                s_h.join().unwrap_or_default(),
                a_h.join().unwrap_or_default(),
                v_h.join().ok().flatten(),
            )
        } else {
            (Vec::new(), Vec::new(), None)
        };
        (songs_res, albums_res, vis_res, bio_h.join().ok().flatten())
    });

    let mut top_songs = Vec::new();
    for item in raw_songs {
        if item.get("wrapperType").and_then(|v| v.as_str()) != Some("track") {
            continue;
        }
        let title = item.get("trackName").and_then(|v| v.as_str()).unwrap_or("").trim();
        if title.is_empty() {
            continue;
        }
        let raw_art = item.get("artworkUrl100").and_then(|v| v.as_str()).unwrap_or("");
        top_songs.push(OnlineCatalogueTrack {
            title: title.to_string(),
            artist: item.get("artistName").and_then(|v| v.as_str()).unwrap_or(artist_name).to_string(),
            album: item.get("collectionName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            duration_ms: item.get("trackTimeMillis").and_then(|v| v.as_i64()).unwrap_or(0),
            artwork_url: upscale_itunes_art(raw_art, 600),
            track_number: item.get("trackNumber").and_then(|v| v.as_i64()).map(|n| n as i32),
            disc_number: item.get("discNumber").and_then(|v| v.as_i64()).map(|n| n as i32),
            preview_url: item.get("previewUrl").and_then(|v| v.as_str()).map(|s| s.to_string()),
            itunes_id: item.get("trackId").and_then(|v| v.as_i64()).map(|n| n.to_string()),
        });
    }

    let mut albums = Vec::new();
    let mut seen_album_ids = HashSet::new();
    let mut seen_album_keys = HashSet::new();
    for item in raw_albums {
        if item.get("wrapperType").and_then(|v| v.as_str()) != Some("collection") {
            continue;
        }
        let title = item.get("collectionName").and_then(|v| v.as_str()).unwrap_or("").trim();
        if title.is_empty() {
            continue;
        }
        let col_id = item.get("collectionId").and_then(|v| v.as_i64()).map(|n| n.to_string()).unwrap_or_default();
        let col_artist = item.get("artistName").and_then(|v| v.as_str()).unwrap_or(artist_name);
        let rel_date = item.get("releaseDate").and_then(|v| v.as_str()).map(|s| s.to_string());
        let dedupe_key = format!("{}|{}|{}", normalize_key(title), normalize_key(col_artist), rel_date.as_deref().unwrap_or(""));
        if (!col_id.is_empty() && !seen_album_ids.insert(col_id.clone())) || !seen_album_keys.insert(dedupe_key) {
            continue;
        }
        let track_count = item.get("trackCount").and_then(|v| v.as_i64()).map(|n| n as i32);
        let is_feature = normalize_key(col_artist) != key_norm && !normalize_key(col_artist).starts_with(&key_norm);
        let raw_art = item.get("artworkUrl100").and_then(|v| v.as_str()).unwrap_or("");
        albums.push(OnlineCatalogueAlbum {
            id: col_id,
            title: title.to_string(),
            artist: col_artist.to_string(),
            artwork_url: upscale_itunes_art(raw_art, 600),
            year: parse_year(rel_date.as_deref()),
            release_date: rel_date,
            track_count,
            kind: classify_release_kind(title, track_count, is_feature).to_string(),
            url: item.get("collectionViewUrl").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        });
    }
    albums.sort_by(|a, b| b.year.unwrap_or(0).cmp(&a.year.unwrap_or(0)));

    Ok(OnlineArtistPage {
        artist: artist_name.to_string(),
        artist_id,
        hero_url: visuals.as_ref().and_then(|v| v.hero_url.clone()),
        logo_url: visuals.as_ref().and_then(|v| v.logo_url.clone()),
        logo_aspect: visuals.as_ref().map(|v| v.logo_aspect).unwrap_or(1.0),
        motion_url: visuals.as_ref().and_then(|v| v.motion_url.clone()),
        biography,
        url: page_url,
        top_songs,
        albums,
    })
}

pub fn normalize_album_title(input: &str) -> String {
    let mut s = input.trim().to_string();
    let noise = [
        "deluxe", "expanded", "explicit", "clean", "remaster", "remastered",
        "anniversary", "edition", "bonus", "complete", "version", "single", "ep",
    ];
    loop {
        let trimmed = s.trim_end();
        let cut = if trimmed.ends_with(')') {
            trimmed.rfind('(').filter(|&i| {
                let inner = trimmed[i + 1..trimmed.len() - 1].to_ascii_lowercase();
                noise.iter().any(|n| inner.contains(n))
            })
        } else if trimmed.ends_with(']') {
            trimmed.rfind('[').filter(|&i| {
                let inner = trimmed[i + 1..trimmed.len() - 1].to_ascii_lowercase();
                noise.iter().any(|n| inner.contains(n))
            })
        } else {
            None
        };
        if let Some(idx) = cut {
            s = trimmed[..idx].trim_end().to_string();
        } else {
            break;
        }
    }
    for suffix in [" - single", " - ep", " (single)", " (ep)"] {
        if s.to_ascii_lowercase().ends_with(suffix) {
            let new_len = s.len().saturating_sub(suffix.len());
            s.truncate(new_len);
        }
    }
    normalize_key(&s)
}

fn score_album_candidate(
    item: &Value,
    title_key: &str,
    clean_title_key: &str,
    full_artist_key: &str,
    credit_keys: &[String],
) -> i32 {
    let raw_title = item.get("collectionName").and_then(|v| v.as_str()).unwrap_or("");
    let raw_artist = item.get("artistName").and_then(|v| v.as_str()).unwrap_or("");
    let t = normalize_key(raw_title);
    let t_clean = normalize_album_title(raw_title);
    let a = normalize_key(raw_artist);
    if t.is_empty() {
        return -1000;
    }

    let title_score = if t == title_key {
        100
    } else if !clean_title_key.is_empty() && t_clean == clean_title_key {
        92
    } else if t.contains(title_key) || title_key.contains(&t) {
        70
    } else if !clean_title_key.is_empty()
        && (t_clean.contains(clean_title_key) || clean_title_key.contains(&t_clean))
    {
        60
    } else {
        return -1000;
    };

    if credit_keys.is_empty() && full_artist_key.is_empty() {
        return title_score;
    }

    let artist_score = if !full_artist_key.is_empty() && a == full_artist_key {
        80
    } else if let Some(primary) = credit_keys.first()
        && (a == *primary || a.contains(primary.as_str()) || primary.contains(&a))
    {
        let matched_count = credit_keys
            .iter()
            .filter(|ck| a == **ck || a.contains(ck.as_str()) || ck.contains(&a))
            .count();
        65 + (matched_count.min(3) as i32) * 6
    } else if credit_keys
        .iter()
        .any(|ck| !ck.is_empty() && (a == *ck || a.contains(ck.as_str()) || ck.contains(&a)))
    {
        55
    } else if a == "various artists" {
        25
    } else {
        -25
    };

    title_score + artist_score
}

fn pick_best_album_id(
    results: &[Value],
    title_key: &str,
    clean_title_key: &str,
    full_artist_key: &str,
    credit_keys: &[String],
) -> Option<(String, i32)> {
    results
        .iter()
        .filter_map(|item| {
            let id = item.get("collectionId")?.as_i64()?.to_string();
            let score =
                score_album_candidate(item, title_key, clean_title_key, full_artist_key, credit_keys);
            if score >= 80 {
                Some((id, score))
            } else {
                None
            }
        })
        .max_by_key(|(_, score)| *score)
}

fn score_song_for_single_album(
    item: &Value,
    title_key: &str,
    clean_title_key: &str,
    credit_keys: &[String],
) -> i32 {
    let raw_track = item.get("trackName").and_then(|v| v.as_str()).unwrap_or("");
    let raw_artist = item.get("artistName").and_then(|v| v.as_str()).unwrap_or("");
    let raw_col = item.get("collectionName").and_then(|v| v.as_str()).unwrap_or("");
    let tk = normalize_key(raw_track);
    let tk_clean = normalize_album_title(raw_track);
    let ak = normalize_key(raw_artist);
    if tk.is_empty() {
        return -1000;
    }

    let base_track = raw_track
        .split(" (feat.")
        .next()
        .or_else(|| raw_track.split(" (ft.").next())
        .unwrap_or(raw_track);
    let base_key = normalize_key(base_track);

    let title_score = if tk == title_key || base_key == title_key {
        110
    } else if !clean_title_key.is_empty()
        && (tk_clean == clean_title_key || base_key == clean_title_key)
    {
        100
    } else if tk.starts_with(title_key) && tk.len() <= title_key.len() + 28 {
        75
    } else {
        return -1000;
    };

    let artist_score = if credit_keys.is_empty() {
        30
    } else if let Some(primary) = credit_keys.first()
        && (ak == *primary || ak.contains(primary.as_str()) || primary.contains(&ak))
    {
        let track_and_artist = format!("{tk} {ak}");
        let guest_bonus: i32 = credit_keys
            .iter()
            .skip(1)
            .filter(|ck| !ck.is_empty() && track_and_artist.contains(ck.as_str()))
            .count() as i32
            * 25;
        70 + guest_bonus
    } else if credit_keys
        .iter()
        .any(|ck| !ck.is_empty() && (ak == *ck || ak.contains(ck.as_str())))
    {
        50
    } else {
        return -1000;
    };

    let col_and_track_lower = format!("{raw_col} {raw_track}").to_ascii_lowercase();
    let mut edition_penalty = 0;
    for noise in ["instrumental", "karaoke", "sped up", "slowed", "acapella", "a cappella"] {
        if col_and_track_lower.contains(noise) && !title_key.contains(noise) {
            edition_penalty -= 45;
        }
    }

    title_score + artist_score + edition_penalty
}

fn pick_best_song_collection_id(
    results: &[Value],
    title_key: &str,
    clean_title_key: &str,
    credit_keys: &[String],
) -> Option<(String, i32)> {
    results
        .iter()
        .filter_map(|item| {
            let id = item.get("collectionId")?.as_i64()?.to_string();
            let score = score_song_for_single_album(item, title_key, clean_title_key, credit_keys);
            if score >= 120 {
                Some((id, score))
            } else {
                None
            }
        })
        .max_by_key(|(_, score)| *score)
}

pub fn fetch_online_album_page_network(
    title: &str,
    artist: &str,
    collection_id: Option<&str>,
) -> Result<OnlineAlbumPage, String> {
    let title_key = normalize_key(title);
    let clean_title_key = normalize_album_title(title);
    let artist_key = normalize_key(artist);
    if title_key.is_empty() {
        return Err("Album title is required.".to_string());
    }

    let credits = split_artist_credits(artist, &[]);
    let credit_keys: Vec<String> = credits
        .iter()
        .map(|c| normalize_key(c))
        .filter(|c| !c.is_empty())
        .collect();

    let mut resolved_col_id = collection_id
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_string());
    if resolved_col_id.is_none() {
        let mut queries = Vec::new();
        if let Some(primary) = credits.first() {
            queries.push(format!("{primary} {title}"));
        }
        if credits.len() >= 2 {
            queries.push(format!("{} {} {title}", credits[0], credits[1]));
        }
        if !artist.trim().is_empty() {
            let full_q = format!("{artist} {title}");
            if !queries.iter().any(|q| q.eq_ignore_ascii_case(&full_q)) {
                queries.push(full_q);
            }
        }
        queries.push(title.to_string());

        let mut best_match: Option<(String, i32)> = None;
        for (q_idx, query) in queries.iter().enumerate() {
            let limit = if q_idx + 1 == queries.len() { 25 } else { 15 };
            let url = format!(
                "{ITUNES_BASE}/search?term={}&entity=album&limit={limit}",
                percent_encode(query)
            );
            let Ok(data) = get_json(&url) else {
                continue;
            };
            let Some(arr) = data.get("results").and_then(|v| v.as_array()) else {
                continue;
            };
            if let Some((cid, score)) =
                pick_best_album_id(arr, &title_key, &clean_title_key, &artist_key, &credit_keys)
            {
                if best_match.as_ref().map(|(_, s)| score > *s).unwrap_or(true) {
                    best_match = Some((cid, score));
                }
                if score >= 155 {
                    break;
                }
            }
        }
        resolved_col_id = best_match.map(|(cid, _)| cid);

        if resolved_col_id.is_none()
            && let Some(primary) = credits.first()
            && let Ok(Some((aid, _, _))) = resolve_itunes_artist(primary)
        {
            let (artist_albums, artist_songs) = std::thread::scope(|s| {
                let ha = s.spawn(|| lookup_artist_items(&aid, "album", 200));
                let hs = s.spawn(|| lookup_artist_items(&aid, "song", 200));
                (ha.join().unwrap_or_default(), hs.join().unwrap_or_default())
            });
            if let Some((cid, _)) = pick_best_album_id(
                &artist_albums,
                &title_key,
                &clean_title_key,
                &artist_key,
                &credit_keys,
            ) {
                resolved_col_id = Some(cid);
            } else if let Some((cid, _)) =
                pick_best_song_collection_id(&artist_songs, &title_key, &clean_title_key, &credit_keys)
            {
                resolved_col_id = Some(cid);
            }
        }

        if resolved_col_id.is_none() {
            let q = credits
                .first()
                .map(|p| format!("{p} {title}"))
                .unwrap_or_else(|| title.to_string());
            let song_url = format!("{ITUNES_BASE}/search?term={}&entity=song&limit=15", percent_encode(&q));
            if let Ok(data) = get_json(&song_url)
                && let Some(arr) = data.get("results").and_then(|v| v.as_array())
            {
                resolved_col_id =
                    pick_best_song_collection_id(arr, &title_key, &clean_title_key, &credit_keys)
                        .map(|(cid, _)| cid);
            }
        }
    }

    let Some(col_id) = resolved_col_id else {
        return Err("Album not found in online catalogue.".to_string());
    };

    let url = format!("{ITUNES_BASE}/lookup?id={col_id}&entity=song&limit=200");
    let data = get_json(&url)?;
    let results = data
        .get("results")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut album_art = String::new();
    let mut release_date = None;
    let mut genre = None;
    let mut copyright = None;
    let mut view_url = String::new();
    let mut album_artist = artist.to_string();
    let mut album_title = title.to_string();
    let mut artist_id: Option<String> = None;
    let mut tracks = Vec::new();

    for item in &results {
        match item.get("wrapperType").and_then(|v| v.as_str()) {
            Some("collection") => {
                album_title = item.get("collectionName").and_then(|v| v.as_str()).unwrap_or(title).to_string();
                album_artist = item.get("artistName").and_then(|v| v.as_str()).unwrap_or(artist).to_string();
                album_art = upscale_itunes_art(item.get("artworkUrl100").and_then(|v| v.as_str()).unwrap_or(""), 1000);
                release_date = item.get("releaseDate").and_then(|v| v.as_str()).map(|s| s.to_string());
                genre = item.get("primaryGenreName").and_then(|v| v.as_str()).map(|s| s.to_string());
                copyright = item.get("copyright").and_then(|v| v.as_str()).map(|s| s.to_string());
                view_url = item.get("collectionViewUrl").and_then(|v| v.as_str()).unwrap_or("").to_string();
                artist_id = item.get("artistId").and_then(|v| v.as_i64()).map(|n| n.to_string());
            }
            Some("track") => {
                let tname = item.get("trackName").and_then(|v| v.as_str()).unwrap_or("").trim();
                if tname.is_empty() {
                    continue;
                }
                let raw_art = item.get("artworkUrl100").and_then(|v| v.as_str()).unwrap_or("");
                tracks.push(OnlineCatalogueTrack {
                    title: tname.to_string(),
                    artist: item.get("artistName").and_then(|v| v.as_str()).unwrap_or(&album_artist).to_string(),
                    album: album_title.clone(),
                    duration_ms: item.get("trackTimeMillis").and_then(|v| v.as_i64()).unwrap_or(0),
                    artwork_url: if raw_art.is_empty() {
                        album_art.clone()
                    } else {
                        upscale_itunes_art(raw_art, 600)
                    },
                    track_number: item.get("trackNumber").and_then(|v| v.as_i64()).map(|n| n as i32),
                    disc_number: item.get("discNumber").and_then(|v| v.as_i64()).map(|n| n as i32),
                    preview_url: item.get("previewUrl").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    itunes_id: item.get("trackId").and_then(|v| v.as_i64()).map(|n| n.to_string()),
                });
            }
            _ => {}
        }
    }

    tracks.sort_by_key(|t| (t.disc_number.unwrap_or(1), t.track_number.unwrap_or(999)));

    let mut more_by_artist = Vec::new();
    if let Some(ref aid) = artist_id {
        for item in lookup_artist_items(aid, "album", 16) {
            if item.get("wrapperType").and_then(|v| v.as_str()) != Some("collection") {
                continue;
            }
            let cid = item.get("collectionId").and_then(|v| v.as_i64()).map(|n| n.to_string()).unwrap_or_default();
            let ctitle = item.get("collectionName").and_then(|v| v.as_str()).unwrap_or("").trim();
            if ctitle.is_empty() || cid == col_id || normalize_key(ctitle) == title_key {
                continue;
            }
            let rdate = item.get("releaseDate").and_then(|v| v.as_str()).map(|s| s.to_string());
            let tc = item.get("trackCount").and_then(|v| v.as_i64()).map(|n| n as i32);
            more_by_artist.push(OnlineCatalogueAlbum {
                id: cid,
                title: ctitle.to_string(),
                artist: item.get("artistName").and_then(|v| v.as_str()).unwrap_or(&album_artist).to_string(),
                artwork_url: upscale_itunes_art(item.get("artworkUrl100").and_then(|v| v.as_str()).unwrap_or(""), 600),
                year: parse_year(rdate.as_deref()),
                release_date: rdate,
                track_count: tc,
                kind: classify_release_kind(ctitle, tc, false).to_string(),
                url: item.get("collectionViewUrl").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            });
        }
        more_by_artist.sort_by(|a, b| b.year.unwrap_or(0).cmp(&a.year.unwrap_or(0)));
        more_by_artist.truncate(12);
    }

    Ok(OnlineAlbumPage {
        title: album_title,
        artist: album_artist,
        collection_id: Some(col_id),
        artwork_url: album_art,
        year: parse_year(release_date.as_deref()),
        release_date,
        genre,
        copyright,
        url: view_url,
        tracks,
        more_by_artist,
    })
}

pub fn fetch_online_artist_page(
    db: &LokalDb,
    artist_name: &str,
    apple_artist_id: Option<&str>,
    lastfm_api_key: Option<&str>,
    force_refresh: bool,
) -> Result<OnlineArtistPage, String> {
    let key_norm = normalize_key(artist_name);
    if key_norm.is_empty() {
        return Err("Artist name is required.".to_string());
    }
    let cache_key = format!("artist_page_v1:{key_norm}");
    if !force_refresh
        && let Some(cached) = read_cached::<OnlineArtistPage>(db, &cache_key, CACHE_TTL_MS)
    {
        return Ok(cached);
    }
    let page = fetch_online_artist_page_network(artist_name, apple_artist_id, lastfm_api_key)?;
    if !page.top_songs.is_empty() || !page.albums.is_empty() || page.hero_url.is_some() {
        write_cached(db, &cache_key, &page);
    }
    Ok(page)
}

pub fn fetch_online_album_page(
    db: &LokalDb,
    title: &str,
    artist: &str,
    collection_id: Option<&str>,
    force_refresh: bool,
) -> Result<OnlineAlbumPage, String> {
    let title_key = normalize_key(title);
    let artist_key = normalize_key(artist);
    if title_key.is_empty() {
        return Err("Album title is required.".to_string());
    }
    let cache_key = format!("album_page_v1:{artist_key}:{title_key}");
    if !force_refresh
        && let Some(cached) = read_cached::<OnlineAlbumPage>(db, &cache_key, CACHE_TTL_MS)
    {
        return Ok(cached);
    }
    let page = fetch_online_album_page_network(title, artist, collection_id)?;
    if !page.tracks.is_empty() {
        write_cached(db, &cache_key, &page);
    }
    Ok(page)
}

pub fn fetch_artist_portrait_network(artist: &str) -> Option<String> {
    let primary = split_artist_credits(artist, &[])
        .into_iter()
        .next()
        .unwrap_or_else(|| artist.trim().to_string());
    let key = normalize_key(&primary);
    if key.is_empty() {
        return None;
    }
    let pick_deezer_pic = |obj: &Value| -> Option<String> {
        for field in ["picture_xl", "picture_big", "picture_medium"] {
            if let Some(u) = obj.get(field).and_then(|v| v.as_str())
                && u.starts_with("https://")
                && !u.contains("/artist//")
            {
                return Some(u.to_string());
            }
        }
        None
    };

    let url1 = format!("https://api.deezer.com/search/artist?q={}&limit=10", percent_encode(&primary));
    if let Ok(val) = get_json(&url1)
        && let Some(arr) = val.get("data").and_then(|v| v.as_array())
    {
        for item in arr {
            let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if normalize_key(name) == key
                && let Some(pic) = pick_deezer_pic(item)
            {
                return Some(pic);
            }
        }
    }

    if let Ok(page) = fetch_online_artist_page_network(&primary, None, None)
        && let Some(img) = page.hero_url
    {
        return Some(img);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_and_classify_release_kind() {
        assert_eq!(normalize_key("Kiasmos & Nils Frahm!"), "kiasmos nils frahm");
        assert_eq!(classify_release_kind("Summer - EP", Some(4), false), "ep");
        assert_eq!(classify_release_kind("Solo", Some(1), false), "single");
        assert_eq!(classify_release_kind("Greatest Hits", Some(20), false), "compilation");
        assert_eq!(classify_release_kind("Live at O2", Some(12), false), "live");
        assert_eq!(classify_release_kind("Collab", Some(10), true), "feature");
    }

    #[test]
    fn multi_artist_album_and_single_parent_scoring() {
        let candidates = vec![
            serde_json::json!({"collectionId": 1001, "collectionName": "Whole Lotta Red", "artistName": "Playboi Carti"}),
            serde_json::json!({"collectionId": 1002, "collectionName": "Whole Lotta Red (Tribute)", "artistName": "Cover Band"}),
        ];
        let credits: Vec<String> = split_artist_credits("Playboi Carti, Kanye West", &[])
            .into_iter()
            .map(|c| normalize_key(&c))
            .collect();
        let best = pick_best_album_id(
            &candidates,
            &normalize_key("Whole Lotta Red"),
            &normalize_album_title("Whole Lotta Red"),
            &normalize_key("Playboi Carti, Kanye West"),
            &credits,
        );
        assert_eq!(best.map(|(id, _)| id).as_deref(), Some("1001"));

        let songs = vec![
            serde_json::json!({"collectionId": 1529341435i64, "collectionName": "BUBBA (Instrumental)", "artistName": "KAYTRANADA", "trackName": "10% (Instrumental)"}),
            serde_json::json!({"collectionId": 1490035834i64, "collectionName": "BUBBA", "artistName": "KAYTRANADA", "trackName": "10% (feat. Kali Uchis)"}),
        ];
        let kcredits = vec!["kaytranada".to_string(), "kali uchis".to_string()];
        assert_eq!(
            pick_best_song_collection_id(&songs, "10", "10", &kcredits)
                .map(|(id, _)| id)
                .as_deref(),
            Some("1490035834")
        );
    }

    #[test]
    fn parses_apple_artist_visuals_script() {
        let html = r#"<script id="serialized-server-data" type="application/json">
        {"data":[{"header":{"artistLogo":{"dictionary":{"url":"https://is1-ssl.mzstatic.com/image/thumb/logo/{w}x{h}{c}.{f}","width":1000,"height":250}},"artwork":{"dictionary":{"url":"https://is1-ssl.mzstatic.com/image/thumb/hero/{w}x{h}{c}.{f}","width":2400,"height":1200}},"videoArtwork":{"dictionary":{"motionArtistSquare1x1":{"video":"https://mvod.itunes.apple.com/motion.m3u8"}}}}}] }
        </script>"#;
        let vis = parse_apple_artist_visuals(html).unwrap();
        assert_eq!(
            vis.hero_url.as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/hero/1200x600bb.jpg")
        );
        assert_eq!(
            vis.motion_url.as_deref(),
            Some("https://mvod.itunes.apple.com/motion.m3u8")
        );
    }
}
