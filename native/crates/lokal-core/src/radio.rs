use crate::db::LokalDb;
use crate::settings::{RadioApiSpec, RadioStation};
use anyhow::Result;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const RADIO_MIRRORS: &[&str] = &[
    "https://de1.api.radio-browser.info",
    "https://nl1.api.radio-browser.info",
    "https://at1.api.radio-browser.info",
];

const NOVA_METADATA_URL: &str = "https://www.nova.fr/radios-data/www.nova.fr/all.json";

const NOVA_HOSTS: &[(&str, &str)] = &[
    ("radionova.ice.infomaniak.ch", "radio-nova"),
    ("nova-vnt.ice.infomaniak.ch", "nova-classics"),
    ("nova-ln.ice.infomaniak.ch", "nova-lanuit"),
    ("nova-dance.ice.infomaniak.ch", "nova-danse"),
    ("nova-odn.ice.infomaniak.ch", "nova-hip-hop"),
    ("nova-reggae.ice.infomaniak.ch", "nova-reggae"),
    ("nova-soul.ice.infomaniak.ch", "nova-soul"),
    ("nova-nouvo.ice.infomaniak.ch", "nouvo-nova"),
    ("novalaplage.ice.infomaniak.ch", "nova-la-plage"),
];

pub const RADIO_GENRES: &[&str] = &[
    "Top Voted",
    "Jazz",
    "Electronic",
    "Rock",
    "Classical",
    "Hip Hop",
    "Ambient",
    "Soul",
    "Pop",
    "World",
];

pub const RADIO_COUNTRIES: &[(&str, &str)] = &[
    ("", "Worldwide"),
    ("FR", "France"),
    ("US", "United States"),
    ("GB", "United Kingdom"),
    ("DE", "Germany"),
    ("CA", "Canada"),
    ("NL", "Netherlands"),
    ("IT", "Italy"),
    ("ES", "Spain"),
    ("JP", "Japan"),
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RadioNowPlaying {
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    pub cover_url: Option<String>,
    pub duration_secs: Option<f64>,
}

impl RadioNowPlaying {
    pub fn display_line(&self) -> String {
        match (self.artist.trim().is_empty(), self.title.trim().is_empty()) {
            (false, false) => format!("{} — {}", self.artist.trim(), self.title.trim()),
            (true, false) => self.title.trim().to_string(),
            (false, true) => self.artist.trim().to_string(),
            (true, true) => String::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct RbStation {
    stationuuid: String,
    name: String,
    url_resolved: Option<String>,
    url: Option<String>,
    homepage: Option<String>,
    favicon: Option<String>,
    country: Option<String>,
    countrycode: Option<String>,
    tags: Option<String>,
    codec: Option<String>,
    bitrate: Option<u32>,
}

fn http_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build()
        .new_agent()
}

/// Shared 8-second JSON response cache so all 9 Radio Nova stations share ONE request.
fn json_cache() -> &'static Mutex<HashMap<String, (Instant, Value)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Value)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cover_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn fetch_json_cached(url: &str, ttl: Duration) -> Option<Value> {
    if let Some((at, val)) = json_cache().lock().get(url) {
        if at.elapsed() < ttl {
            return Some(val.clone());
        }
    }
    let mut resp = http_agent(7)
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
        .ok()?;
    let val: Value = resp.body_mut().read_json().ok()?;
    let mut guard = json_cache().lock();
    if guard.len() > 64 {
        guard.clear();
    }
    guard.insert(url.to_string(), (Instant::now(), val.clone()));
    Some(val)
}

/// Load the user's curated radio catalog (e.g. Radio Nova) from Electron's `radio_catalog` setting in `lokal.db`.
pub fn load_user_radio_catalog(db: &LokalDb) -> Vec<RadioStation> {
    let Some(raw) = db.get_setting("radio_catalog") else {
        return Vec::new();
    };
    parse_user_radio_catalog_json(&raw)
}

pub fn parse_user_radio_catalog_json(raw: &str) -> Vec<RadioStation> {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(arr) = root.get("stations").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let url = item
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() || !url.starts_with("http") {
            continue;
        }
        let id = item
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("station:{idx}"));
        let genre = item
            .get("genre")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let description = item
            .get("description")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let icon = item
            .get("icon")
            .and_then(|v| v.as_str())
            .filter(|s| s.starts_with("http"))
            .map(str::to_string);
        let api = item
            .get("api")
            .and_then(|v| serde_json::from_value::<RadioApiSpec>(v.clone()).ok())
            .or_else(|| broadcaster_api_for_station(&url));
        let codec = if url.to_ascii_lowercase().ends_with(".aac") {
            "AAC".into()
        } else if url.to_ascii_lowercase().ends_with(".flac") {
            "FLAC".into()
        } else if url.to_ascii_lowercase().ends_with(".opus") {
            "OPUS".into()
        } else {
            "MP3".into()
        };
        let bitrate = if url.contains("-256") {
            256
        } else if url.contains("-320") {
            320
        } else if url.contains("-192") {
            192
        } else if url.contains("-128") {
            128
        } else {
            0
        };
        let lossless = codec == "FLAC";
        out.push(RadioStation {
            id,
            name: title,
            stream_url: url,
            homepage: None,
            favicon: icon,
            country: String::new(),
            country_code: None,
            tags: genre,
            codec,
            bitrate,
            description,
            lossless,
            api,
        });
    }
    out
}

/// Port of `broadcasterApiForStation` from `electron/radio/metadata.js`.
pub fn broadcaster_api_for_station(stream_url: &str) -> Option<RadioApiSpec> {
    let host = url_host(stream_url)?.to_ascii_lowercase();
    let code = NOVA_HOSTS
        .iter()
        .find(|(h, _)| *h == host)
        .map(|(_, c)| *c)?;
    Some(RadioApiSpec {
        kind: "json".into(),
        url: Some(NOVA_METADATA_URL.into()),
        station: None,
        match_expr: Some(format!("radio.code={code}")),
        artist: Some("currentTrack.artist".into()),
        title: Some("currentTrack.title".into()),
        text: None,
        cover: Some("currentTrack.image".into()),
        album: None,
        duration: Some("currentTrack.duration".into()),
    })
}

fn url_host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let host_port = rest.split('/').next()?;
    let host_port = host_port.rsplit('@').next()?;
    Some(host_port.split(':').next()?)
}

fn url_origin_and_path(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    Some((format!("{scheme}://{host_port}"), path.to_string()))
}

/// Traverse dot/bracket path `a.b[0].c` inside a `serde_json::Value`.
pub fn pick_json_path<'a>(data: &'a Value, path: &str) -> Option<&'a Value> {
    if path.trim().is_empty() {
        return None;
    }
    let normalized = path.replace('[', ".").replace(']', "");
    let mut cur = data;
    for part in normalized.split('.').filter(|s| !s.is_empty()) {
        match cur {
            Value::Object(map) => cur = map.get(part)?,
            Value::Array(arr) => {
                let idx: usize = part.parse().ok()?;
                cur = arr.get(idx)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

/// Select an entry from a shared network feed (e.g. Radio Nova's `{ "radios": [...] }`).
pub fn select_entry<'a>(data: &'a Value, match_expr: Option<&str>) -> Option<&'a Value> {
    let Some(expr) = match_expr.map(str::trim).filter(|s| !s.is_empty()) else {
        return Some(data);
    };
    let entries = data
        .as_array()
        .or_else(|| data.get("radios").and_then(|v| v.as_array()));
    let Some(entries) = entries else {
        return Some(data);
    };
    let (path, expected) = expr.split_once('=')?;
    let path = path.trim();
    let expected = expected.trim();
    entries.iter().find(|item| {
        pick_json_path(item, path)
            .and_then(val_as_string)
            .map(|s| s == expected)
            .unwrap_or(false)
    })
}

fn val_as_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn val_as_duration(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return (n > 0.0).then_some(n);
    }
    let s = v.as_str()?.trim();
    let parts: Vec<f64> = s.split(':').filter_map(|p| p.parse::<f64>().ok()).collect();
    match parts.as_slice() {
        [m, s] => Some(m * 60.0 + s),
        [h, m, s] => Some(h * 3600.0 + m * 60.0 + s),
        _ => None,
    }
}

pub fn split_artist_title(text: &str) -> (String, String) {
    let t = text.trim();
    if let Some((a, b)) = t.split_once(" - ") {
        (a.trim().to_string(), b.trim().to_string())
    } else {
        (String::new(), t.to_string())
    }
}

pub fn parse_json_api_now_playing(data: &Value, api: &RadioApiSpec) -> Option<RadioNowPlaying> {
    let entry = select_entry(data, api.match_expr.as_deref())?;
    let (fb_artist, fb_title) = api
        .text
        .as_deref()
        .and_then(|p| pick_json_path(entry, p))
        .and_then(val_as_string)
        .map(|s| split_artist_title(&s))
        .unwrap_or_default();

    let artist = api
        .artist
        .as_deref()
        .and_then(|p| pick_json_path(entry, p))
        .and_then(val_as_string)
        .unwrap_or(fb_artist);
    let title = api
        .title
        .as_deref()
        .and_then(|p| pick_json_path(entry, p))
        .and_then(val_as_string)
        .unwrap_or(fb_title);
    if artist.is_empty() && title.is_empty() {
        return None;
    }
    let cover_url = api
        .cover
        .as_deref()
        .and_then(|p| pick_json_path(entry, p))
        .and_then(val_as_string)
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"));
    let album = api
        .album
        .as_deref()
        .and_then(|p| pick_json_path(entry, p))
        .and_then(val_as_string);
    let duration_secs = api
        .duration
        .as_deref()
        .and_then(|p| pick_json_path(entry, p))
        .and_then(val_as_duration);
    Some(RadioNowPlaying {
        artist,
        title,
        album,
        cover_url,
        duration_secs,
    })
}

pub fn parse_icecast_now_playing(data: &Value, stream_url: &str) -> Option<RadioNowPlaying> {
    let sources = data.get("icestats")?.get("source")?;
    let rows: Vec<&Value> = match sources {
        Value::Array(a) => a.iter().collect(),
        obj => vec![obj],
    };
    let wanted_path = url_origin_and_path(stream_url).map(|(_, p)| p).unwrap_or_default();
    let source = rows
        .iter()
        .copied()
        .find(|item| {
            item.get("listenurl")
                .and_then(|v| v.as_str())
                .and_then(url_origin_and_path)
                .map(|(_, p)| p == wanted_path)
                .unwrap_or(false)
        })
        .or_else(|| {
            if rows.len() == 1 && rows[0].get("listenurl").is_none() {
                Some(rows[0])
            } else {
                None
            }
        })?;
    let raw = source
        .get("song")
        .or_else(|| source.get("yp_currently_playing"))
        .or_else(|| source.get("title"))
        .and_then(|v| v.as_str())?
        .trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("unknown") || raw.eq_ignore_ascii_case("offline") {
        return None;
    }
    let (artist, title) = split_artist_title(raw);
    if title.is_empty() {
        return None;
    }
    Some(RadioNowPlaying {
        artist,
        title,
        ..Default::default()
    })
}

/// Adaptive album artwork lookup via iTunes Search API when a station reports
/// `"Artist - Title"` without a cover URL. Cached per `artist|title`.
pub fn cover_for_song(artist: &str, title: &str) -> Option<String> {
    let norm = |s: &str| -> String {
        s.to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let wanted_artist = norm(artist);
    let wanted_title = norm(title);
    if wanted_title.is_empty() {
        return None;
    }
    let key = format!("{wanted_artist}|{wanted_title}");
    if let Some(hit) = cover_cache().lock().get(&key) {
        return hit.clone();
    }

    let term = format!("{artist} {title}").trim().to_string();
    let url = format!(
        "https://itunes.apple.com/search?term={}&media=music&entity=song&limit=5",
        url_encode(&term)
    );
    let cover = fetch_json_cached(&url, Duration::from_secs(3600)).and_then(|data| {
        let results = data.get("results")?.as_array()?;
        results.iter().find_map(|item| {
            let t = norm(item.get("trackName")?.as_str()?);
            let a = norm(item.get("artistName")?.as_str().unwrap_or(""));
            let title_ok = t == wanted_title || t.starts_with(&format!("{wanted_title} "));
            let artist_ok = wanted_artist.is_empty()
                || a.contains(&wanted_artist)
                || wanted_artist.contains(&a);
            if title_ok && artist_ok {
                let art = item.get("artworkUrl100")?.as_str()?;
                Some(art.replace("100x100bb.", "600x600bb."))
            } else {
                None
            }
        })
    });

    let mut guard = cover_cache().lock();
    if guard.len() > 256 {
        guard.clear();
    }
    guard.insert(key, cover.clone());
    cover
}

/// Fetch live adaptive metadata (artist, title, cover) for a station using its
/// broadcaster API (Radio Nova, AzuraCast, laut.fm, Icecast, SHOUTcast).
pub fn fetch_station_now_playing(station: &RadioStation) -> Option<RadioNowPlaying> {
    let api = station
        .api
        .clone()
        .or_else(|| broadcaster_api_for_station(&station.stream_url));

    let mut song = None;
    if let Some(spec) = api {
        let kind = spec.kind.to_ascii_lowercase();
        if kind == "json" {
            if let Some(url) = spec.url.as_deref() {
                if let Some(data) = fetch_json_cached(url, Duration::from_secs(8)) {
                    song = parse_json_api_now_playing(&data, &spec);
                }
            }
        } else if kind == "lautfm" {
            if let Some(st) = spec.station.as_deref() {
                let url = format!(
                    "https://api.laut.fm/station/{}/current_song",
                    url_encode(st)
                );
                if let Some(data) = fetch_json_cached(&url, Duration::from_secs(12)) {
                    let artist = data
                        .get("artist")
                        .and_then(|a| a.get("name"))
                        .and_then(val_as_string)
                        .unwrap_or_default();
                    let title = data.get("title").and_then(val_as_string).unwrap_or_default();
                    if !title.is_empty() {
                        song = Some(RadioNowPlaying {
                            artist,
                            title,
                            album: data.get("album").and_then(val_as_string),
                            cover_url: None,
                            duration_secs: data.get("length").and_then(val_as_duration),
                        });
                    }
                }
            }
        } else if kind == "azuracast" {
            if let Some(url) = spec.url.as_deref() {
                if let Some(data) = fetch_json_cached(url, Duration::from_secs(12)) {
                    let entry = if let Some(arr) = data.as_array() {
                        arr.iter()
                            .find(|item| {
                                let sc = item
                                    .get("station")
                                    .and_then(|s| s.get("shortcode"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                spec.station
                                    .as_deref()
                                    .map(|w| w.eq_ignore_ascii_case(sc))
                                    .unwrap_or(false)
                            })
                            .or_else(|| arr.first())
                    } else {
                        Some(&data)
                    };
                    if let Some(np) = entry.and_then(|e| e.get("now_playing")) {
                        if let Some(s) = np.get("song") {
                            let (fa, ft) = s
                                .get("text")
                                .and_then(val_as_string)
                                .map(|t| split_artist_title(&t))
                                .unwrap_or_default();
                            let artist = s.get("artist").and_then(val_as_string).unwrap_or(fa);
                            let title = s.get("title").and_then(val_as_string).unwrap_or(ft);
                            if !title.is_empty() {
                                song = Some(RadioNowPlaying {
                                    artist,
                                    title,
                                    album: s.get("album").and_then(val_as_string),
                                    cover_url: s
                                        .get("art")
                                        .and_then(val_as_string)
                                        .filter(|u| u.starts_with("http")),
                                    duration_secs: np.get("duration").and_then(val_as_duration),
                                });
                            }
                        }
                    }
                }
            }
        }
    } else if let Some((origin, _)) = url_origin_and_path(&station.stream_url) {
        let ice_url = format!("{origin}/status-json.xsl");
        if let Some(data) = fetch_json_cached(&ice_url, Duration::from_secs(20)) {
            song = parse_icecast_now_playing(&data, &station.stream_url);
        }
        if song.is_none() {
            let sc_url = format!("{origin}/stats?sid=1&json=1");
            if let Some(data) = fetch_json_cached(&sc_url, Duration::from_secs(20)) {
                if let Some(raw) = data.get("songtitle").and_then(|v| v.as_str()) {
                    let (artist, title) = split_artist_title(raw);
                    if !title.is_empty() {
                        song = Some(RadioNowPlaying {
                            artist,
                            title,
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }

    if let Some(mut s) = song {
        if s.cover_url.is_none() && !s.title.is_empty() && !s.artist.is_empty() {
            s.cover_url = cover_for_song(&s.artist, &s.title);
        }
        return Some(s);
    }
    None
}

/// Fetch live stations from the public Radio Browser directory.
pub fn fetch_stations(query: &str, tag: Option<&str>, limit: usize) -> Result<Vec<RadioStation>> {
    fetch_stations_filtered(query, tag, "", limit)
}

pub fn fetch_stations_filtered(
    query: &str,
    tag: Option<&str>,
    country_code: &str,
    limit: usize,
) -> Result<Vec<RadioStation>> {
    let agent = http_agent(7);

    let mut params = vec![
        "order=votes".to_string(),
        "reverse=true".to_string(),
        "hidebroken=true".to_string(),
        format!("limit={limit}"),
    ];
    if !query.trim().is_empty() {
        params.push(format!("name={}", url_encode(query.trim())));
    }
    if let Some(t) = tag {
        let t_trim = t.trim();
        if !t_trim.is_empty() && !t_trim.eq_ignore_ascii_case("Top Voted") {
            params.push(format!("tag={}", url_encode(&t_trim.to_ascii_lowercase())));
        }
    }
    if !country_code.trim().is_empty() {
        params.push(format!(
            "countrycode={}",
            url_encode(&country_code.trim().to_ascii_uppercase())
        ));
    }

    let path = if query.trim().is_empty()
        && country_code.trim().is_empty()
        && tag
            .map(|t| t.trim().is_empty() || t.eq_ignore_ascii_case("Top Voted"))
            .unwrap_or(true)
    {
        format!("/json/stations/topvote/{limit}?hidebroken=true")
    } else {
        format!("/json/stations/search?{}", params.join("&"))
    };

    let mut last_err = None;
    for base in RADIO_MIRRORS {
        let url = format!("{base}{path}");
        match agent
            .get(&url)
            .header(
                "User-Agent",
                "Lokal-Rust/2.0 (https://github.com/lokal-music/desktop)",
            )
            .call()
        {
            Ok(mut resp) => {
                if let Ok(items) = resp.body_mut().read_json::<Vec<RbStation>>() {
                    let stations: Vec<RadioStation> = items
                        .into_iter()
                        .filter_map(|s| {
                            let stream_url = s
                                .url_resolved
                                .filter(|u| !u.is_empty())
                                .or(s.url)
                                .filter(|u| u.starts_with("http"))?;
                            let name = s.name.trim().to_string();
                            if name.is_empty() {
                                return None;
                            }
                            let codec = s.codec.unwrap_or_else(|| "STREAM".into());
                            let codec_up = codec.to_ascii_uppercase();
                            let lossless = codec_up.contains("FLAC") || codec_up.contains("WAV");
                            let api = broadcaster_api_for_station(&stream_url);
                            Some(RadioStation {
                                id: s.stationuuid,
                                name,
                                stream_url,
                                homepage: s.homepage.filter(|h| !h.is_empty()),
                                favicon: s.favicon.filter(|f| f.starts_with("http")),
                                country: s.country.unwrap_or_default(),
                                country_code: s.countrycode.filter(|c| !c.is_empty()),
                                tags: s.tags.unwrap_or_default(),
                                codec,
                                bitrate: s.bitrate.unwrap_or(0),
                                description: None,
                                lossless,
                                api,
                            })
                        })
                        .collect();
                    return Ok(stations);
                }
            }
            Err(e) => last_err = Some(e),
        }
    }

    Err(anyhow::anyhow!(
        "Radio Browser unreachable: {}",
        last_err.map(|e| e.to_string()).unwrap_or_default()
    ))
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
    fn radio_nova_json_and_icecast_parsers_work() {
        let nova = serde_json::json!({
            "radios": [
                {
                    "radio": { "code": "nova-classics" },
                    "currentTrack": {
                        "artist": "Fela Kuti",
                        "title": "Zombie",
                        "image": "https://cdn.nova.fr/zombie.jpg",
                        "duration": "3:45"
                    }
                },
                {
                    "radio": { "code": "radio-nova" },
                    "currentTrack": {
                        "artist": "Khruangbin",
                        "title": "Time (You and I)",
                        "image": "https://cdn.nova.fr/khruangbin.jpg",
                        "duration": 342
                    }
                }
            ]
        });
        let api = broadcaster_api_for_station("https://radionova.ice.infomaniak.ch/radionova-256.aac")
            .expect("should match radio nova host");
        let np = parse_json_api_now_playing(&nova, &api).expect("should parse radio nova track");
        assert_eq!(np.artist, "Khruangbin");
        assert_eq!(np.title, "Time (You and I)");
        assert_eq!(np.cover_url.as_deref(), Some("https://cdn.nova.fr/khruangbin.jpg"));
        assert_eq!(np.duration_secs, Some(342.0));

        let ice = serde_json::json!({
            "icestats": {
                "source": [
                    { "listenurl": "http://host:8000/other", "title": "Wrong - Song" },
                    { "listenurl": "http://host:8000/live", "song": "Daft Punk - Voyager" }
                ]
            }
        });
        let ice_np = parse_icecast_now_playing(&ice, "http://host:8000/live").unwrap();
        assert_eq!(ice_np.artist, "Daft Punk");
        assert_eq!(ice_np.title, "Voyager");
        assert_eq!(ice_np.display_line(), "Daft Punk — Voyager");
    }
}
