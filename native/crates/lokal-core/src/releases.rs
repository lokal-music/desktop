//! Home → Releases & Followed Artists backend (1:1 port of Electron `src/newReleases.js`,
//! `electron/online/releaseDates.js`, `src/discoveryArtists.js`, and `electron/online/appleMusic.js`).

use crate::catalogue::{self, percent_encode};
use crate::db::LokalDb;
use crate::lyrics::decode_base64_utf8;
use anyhow::{Result, anyhow};
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;

pub const RELEASE_LIMIT: usize = 100;
pub const NEW_RELEASE_DAYS: i64 = 7;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const RELEASES_CACHE_KEY: &str = "home:releases:v1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseItem {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub seed_artist: String,
    #[serde(default)]
    pub release_date: String,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub release_type: String,
    #[serde(default)]
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub rank: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SavedReleases {
    pub items: Vec<ReleaseItem>,
    pub checked_at: i64,
    pub artists: usize,
    pub failures: usize,
    pub added: usize,
}

#[derive(Debug, Clone)]
pub enum ReleaseCheckUpdate {
    Progress {
        done: usize,
        total: usize,
        items: Vec<ReleaseItem>,
        added: usize,
    },
    Done(SavedReleases),
}

fn http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(12)))
            .build()
            .new_agent()
    })
}

pub fn discovery_artist_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Accent-insensitive, punctuation-normalized name matching Electron's `releaseDates.js::plain`.
pub fn plain_artist_name(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut prev_space = true;
    for ch in value.chars() {
        let folded = match ch {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'a',
            'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => 'i',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'u',
            'ñ' | 'Ñ' => 'n',
            'ç' | 'Ç' => 'c',
            'ý' | 'ÿ' | 'Ý' => 'y',
            other => other,
        };
        if folded.is_alphanumeric() {
            for lc in folded.to_lowercase() {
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

pub fn release_key(r: &ReleaseItem) -> String {
    format!("{}\0{}", discovery_artist_key(&r.artist), discovery_artist_key(&r.title))
}

fn release_date_str(r: &ReleaseItem) -> String {
    if !r.release_date.trim().is_empty() {
        r.release_date.trim().to_string()
    } else {
        r.year.map(|y| y.to_string()).unwrap_or_default()
    }
}

fn parse_yyyy_mm_dd_utc_ms(date: &str) -> Option<i64> {
    let prefix = date.get(..10)?;
    let d = NaiveDate::parse_from_str(prefix, "%Y-%m-%d").ok()?;
    let dt = Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0)?);
    Some(dt.timestamp_millis())
}

/// True iff the release has a full `YYYY-MM-DD` date and came out strictly less than 7 days ago (UTC).
pub fn is_new_release(r: &ReleaseItem, now_ms: i64) -> bool {
    let ds = release_date_str(r);
    let Some(released_ms) = parse_yyyy_mm_dd_utc_ms(&ds) else {
        return false;
    };
    let age = now_ms - released_ms;
    age >= 0 && age < NEW_RELEASE_DAYS * DAY_MS
}

/// Format a plain `YYYY-MM-DD` release date in UTC so it never slips a day west of Greenwich.
pub fn format_release_date_utc(date_str: &str, year: Option<i32>) -> String {
    let trimmed = date_str.trim();
    if let Some(prefix) = trimmed.get(..10) {
        if let Ok(d) = NaiveDate::parse_from_str(prefix, "%Y-%m-%d") {
            return d.format("%b %-d, %Y").to_string();
        }
    }
    if let Some(y) = year.filter(|&y| y > 0) {
        return y.to_string();
    }
    trimmed.chars().take(4).collect()
}

pub fn format_ago(ts_ms: i64, now_ms: i64) -> String {
    if ts_ms <= 0 {
        return String::new();
    }
    let diff = (now_ms - ts_ms).max(0);
    if diff < 45_000 {
        return "Just now".to_string();
    }
    let minutes = (diff + 30_000) / 60_000;
    if minutes < 60 {
        return format!("{minutes} min ago");
    }
    let hours = (minutes + 30) / 60;
    if hours < 24 {
        return format!("{hours} h ago");
    }
    chrono::DateTime::from_timestamp_millis(ts_ms)
        .map(|dt| dt.format("%b %-d, %Y").to_string())
        .unwrap_or_default()
}

/// Deduplicates, filters out future-dated items, sorts newest-first (tie-break by `rank`),
/// and caps at `limit` (`100`).
pub fn latest_releases(items: Vec<ReleaseItem>, now_ms: i64, limit: usize) -> Vec<ReleaseItem> {
    let cur_year = chrono::DateTime::from_timestamp_millis(now_ms)
        .map(|d| d.year())
        .unwrap_or(2026);
    let mut filtered: Vec<ReleaseItem> = items
        .into_iter()
        .filter(|r| !r.title.trim().is_empty() && !r.artist.trim().is_empty())
        .filter(|r| {
            let ds = release_date_str(r);
            let Ok(yr) = ds.chars().take(4).collect::<String>().parse::<i32>() else {
                return false;
            };
            if yr <= 0 || yr > cur_year {
                return false;
            }
            if let Some(ms) = parse_yyyy_mm_dd_utc_ms(&ds) {
                if ms > now_ms {
                    return false;
                }
            }
            true
        })
        .collect();

    filtered.sort_by(|a, b| {
        release_date_str(b)
            .cmp(&release_date_str(a))
            .then_with(|| a.rank.cmp(&b.rank))
    });

    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(limit.min(filtered.len()));
    for r in filtered {
        if seen.insert(release_key(&r)) {
            out.push(r);
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

pub fn load_saved_releases(db: &LokalDb) -> Option<SavedReleases> {
    let (raw, _) = db.get_cached_json("discovery", RELEASES_CACHE_KEY)?;
    serde_json::from_str::<SavedReleases>(&raw).ok()
}

pub fn save_releases_cache(db: &LokalDb, saved: &SavedReleases) {
    if let Ok(json) = serde_json::to_string(saved) {
        let _ = db.save_cached_json("discovery", RELEASES_CACHE_KEY, &json);
    }
}

/// Deezer public catalogue lookup (exact normalized artist name match, sorted by `nb_fan`).
pub fn fetch_deezer_artist_releases(artist: &str) -> Result<Option<Vec<ReleaseItem>>> {
    let wanted = plain_artist_name(artist);
    if wanted.is_empty() {
        return Ok(None);
    }
    let search_url = format!(
        "https://api.deezer.com/search/artist?q={}&limit=10",
        percent_encode(artist)
    );
    let body: Value = http_agent()
        .get(&search_url)
        .header("Accept", "application/json")
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()?
        .body_mut()
        .read_json()?;
    if body.get("error").is_some() {
        return Err(anyhow!("Deezer returned an error"));
    }
    let Some(data) = body.get("data").and_then(|v| v.as_array()) else {
        return Ok(None);
    };
    let best = data
        .iter()
        .filter(|item| {
            item.get("name")
                .and_then(|v| v.as_str())
                .map(|n| plain_artist_name(n) == wanted)
                .unwrap_or(false)
        })
        .max_by_key(|item| item.get("nb_fan").and_then(|v| v.as_u64()).unwrap_or(0));

    let Some(artist_obj) = best else {
        return Ok(None);
    };
    let Some(artist_id) = artist_obj.get("id").and_then(|v| v.as_u64()) else {
        return Ok(None);
    };
    let matched_name = artist_obj
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(artist)
        .to_string();

    let albums_url = format!("https://api.deezer.com/artist/{artist_id}/albums?limit=100");
    let albums_body: Value = http_agent()
        .get(&albums_url)
        .header("Accept", "application/json")
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()?
        .body_mut()
        .read_json()?;
    let Some(arr) = albums_body.get("data").and_then(|v| v.as_array()) else {
        return Ok(None);
    };

    let mut out = Vec::new();
    for (rank, item) in arr.iter().enumerate() {
        let Some(title) = item.get("title").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let Some(rdate) = item.get("release_date").and_then(|v| v.as_str()) else {
            continue;
        };
        if parse_yyyy_mm_dd_utc_ms(rdate).is_none() {
            continue;
        }
        let year = rdate.get(..4).and_then(|y| y.parse::<i32>().ok());
        let rtype = match item.get("record_type").and_then(|v| v.as_str()).unwrap_or("") {
            "single" => "single",
            "ep" => "ep",
            _ => "album",
        };
        let art = item
            .get("cover_xl")
            .or_else(|| item.get("cover_big"))
            .or_else(|| item.get("cover_medium"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);

        out.push(ReleaseItem {
            title: title.to_string(),
            artist: matched_name.clone(),
            seed_artist: artist.to_string(),
            release_date: rdate[..10].to_string(),
            year,
            release_type: rtype.to_string(),
            artwork_url: art,
            source: "deezer".to_string(),
            rank,
        });
    }
    if out.is_empty() {
        Ok(None)
    } else {
        Ok(Some(out))
    }
}

/// Fallback when Deezer doesn't have the artist: iTunes public albums API (exact dates + artwork),
/// then existing `catalogue::fetch_online_artist_page_network`.
pub fn fetch_fallback_artist_releases(artist: &str) -> Result<Vec<ReleaseItem>> {
    let wanted = plain_artist_name(artist);
    if !wanted.is_empty() {
        let url = format!(
            "https://itunes.apple.com/search?term={}&entity=album&limit=25",
            percent_encode(artist)
        );
        if let Ok(mut resp) = http_agent()
            .get(&url)
            .header("Accept", "application/json")
            .header("User-Agent", "Lokal-Rust/2.0")
            .call()
        {
            if let Ok(body) = resp.body_mut().read_json::<Value>() {
                if let Some(results) = body.get("results").and_then(|v| v.as_array()) {
                    let mut out = Vec::new();
                    for (rank, item) in results.iter().enumerate() {
                        let aname = item.get("artistName").and_then(|v| v.as_str()).unwrap_or("");
                        if plain_artist_name(aname) != wanted {
                            continue;
                        }
                        let Some(title) = item.get("collectionName").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        let raw_date = item.get("releaseDate").and_then(|v| v.as_str()).unwrap_or("");
                        let rdate = raw_date.get(..10).unwrap_or("").to_string();
                        if parse_yyyy_mm_dd_utc_ms(&rdate).is_none() {
                            continue;
                        }
                        let year = rdate.get(..4).and_then(|y| y.parse::<i32>().ok());
                        let tc = item.get("trackCount").and_then(|v| v.as_i64()).map(|n| n as i32);
                        let kind = catalogue::classify_release_kind(title, tc, false);
                        let rtype = match kind {
                            "single" => "single",
                            "ep" => "ep",
                            _ => "album",
                        };
                        let art = item
                            .get("artworkUrl100")
                            .and_then(|v| v.as_str())
                            .map(|u| u.replace("100x100bb", "600x600bb"));
                        out.push(ReleaseItem {
                            title: title.to_string(),
                            artist: aname.to_string(),
                            seed_artist: artist.to_string(),
                            release_date: rdate,
                            year,
                            release_type: rtype.to_string(),
                            artwork_url: art,
                            source: "itunes".to_string(),
                            rank,
                        });
                    }
                    if !out.is_empty() {
                        return Ok(out);
                    }
                }
            }
        }
    }

    let page = catalogue::fetch_online_artist_page_network(artist, None, None)
        .map_err(|e| anyhow!(e))?;
    Ok(page
        .albums
        .into_iter()
        .enumerate()
        .map(|(rank, a)| {
            let rdate = a
                .release_date
                .clone()
                .filter(|d| !d.trim().is_empty())
                .or_else(|| a.year.map(|y| y.to_string()))
                .unwrap_or_default();
            let rtype = match a.kind.as_str() {
                "single" => "single",
                "ep" => "ep",
                _ => "album",
            };
            ReleaseItem {
                title: a.title,
                artist: if a.artist.trim().is_empty() {
                    artist.to_string()
                } else {
                    a.artist
                },
                seed_artist: artist.to_string(),
                release_date: rdate,
                year: a.year,
                release_type: rtype.to_string(),
                artwork_url: (!a.artwork_url.is_empty()).then_some(a.artwork_url),
                source: "catalogue".to_string(),
                rank,
            }
        })
        .collect())
}

pub fn spawn_release_check(
    artists: Vec<String>,
    previous: Option<SavedReleases>,
    cancel: Arc<AtomicBool>,
    tx: mpsc::Sender<ReleaseCheckUpdate>,
) {
    std::thread::Builder::new()
        .name("lokal-releases-check".into())
        .spawn(move || {
            let now_ms = Utc::now().timestamp_millis();
            // Deduplicate names by normalized key
            let mut dedup_map: HashMap<String, String> = HashMap::new();
            let mut names = Vec::new();
            for raw in artists {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let k = discovery_artist_key(trimmed);
                if dedup_map.insert(k, trimmed.to_string()).is_none() {
                    names.push(trimmed.to_string());
                }
            }
            let total = names.len();
            if total == 0 {
                let _ = tx.send(ReleaseCheckUpdate::Done(SavedReleases {
                    items: Vec::new(),
                    checked_at: now_ms,
                    artists: 0,
                    failures: 0,
                    added: 0,
                }));
                return;
            }

            let kept: Vec<ReleaseItem> = previous
                .as_ref()
                .map(|p| {
                    p.items
                        .iter()
                        .filter(|r| {
                            let sk = if r.seed_artist.is_empty() {
                                discovery_artist_key(&r.artist)
                            } else {
                                discovery_artist_key(&r.seed_artist)
                            };
                            dedup_map.contains_key(&sk)
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let known_keys: HashSet<String> = kept.iter().map(release_key).collect();

            let next_idx = Arc::new(AtomicUsize::new(0));
            let done_cnt = Arc::new(AtomicUsize::new(0));
            let fail_cnt = Arc::new(AtomicUsize::new(0));
            let found_acc: Arc<Mutex<Vec<ReleaseItem>>> = Arc::new(Mutex::new(Vec::new()));
            let names_arc = Arc::new(names);
            let kept_arc = Arc::new(kept);
            let known_arc = Arc::new(known_keys);

            let workers = 4.min(total);
            let mut handles = Vec::with_capacity(workers);
            for _ in 0..workers {
                let next_idx = Arc::clone(&next_idx);
                let done_cnt = Arc::clone(&done_cnt);
                let fail_cnt = Arc::clone(&fail_cnt);
                let found_acc = Arc::clone(&found_acc);
                let names_arc = Arc::clone(&names_arc);
                let kept_arc = Arc::clone(&kept_arc);
                let known_arc = Arc::clone(&known_arc);
                let cancel = Arc::clone(&cancel);
                let tx = tx.clone();

                handles.push(std::thread::spawn(move || {
                    loop {
                        if cancel.load(Ordering::Acquire) {
                            break;
                        }
                        let i = next_idx.fetch_add(1, Ordering::Relaxed);
                        if i >= names_arc.len() {
                            break;
                        }
                        let artist_name = &names_arc[i];
                        let lookup = match fetch_deezer_artist_releases(artist_name) {
                            Ok(Some(list)) => Ok(list),
                            _ => fetch_fallback_artist_releases(artist_name),
                        };
                        match lookup {
                            Ok(list) => {
                                if let Ok(mut g) = found_acc.lock() {
                                    g.extend(list);
                                }
                            }
                            Err(_) => {
                                fail_cnt.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        let done = done_cnt.fetch_add(1, Ordering::Relaxed) + 1;
                        if !cancel.load(Ordering::Acquire) {
                            let merged = merge_releases(&kept_arc, &found_acc, now_ms);
                            let added = merged.iter().filter(|r| !known_arc.contains(&release_key(r))).count();
                            let _ = tx.send(ReleaseCheckUpdate::Progress {
                                done,
                                total,
                                items: merged,
                                added,
                            });
                        }
                    }
                }));
            }
            for h in handles {
                let _ = h.join();
            }
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let failures = fail_cnt.load(Ordering::Relaxed);
            if failures == total {
                if let Some(mut prev) = previous {
                    prev.failures = failures;
                    let _ = tx.send(ReleaseCheckUpdate::Done(prev));
                    return;
                }
            }
            let items = merge_releases(&kept_arc, &found_acc, now_ms);
            let added = items.iter().filter(|r| !known_arc.contains(&release_key(r))).count();
            let _ = tx.send(ReleaseCheckUpdate::Done(SavedReleases {
                items,
                checked_at: now_ms,
                artists: total,
                failures,
                added,
            }));
        })
        .ok();
}

fn merge_releases(kept: &[ReleaseItem], found: &Mutex<Vec<ReleaseItem>>, now_ms: i64) -> Vec<ReleaseItem> {
    let mut by_key: HashMap<String, ReleaseItem> = HashMap::with_capacity(kept.len());
    for r in kept {
        by_key.insert(release_key(r), r.clone());
    }
    if let Ok(g) = found.lock() {
        for r in g.iter() {
            by_key.insert(release_key(r), r.clone());
        }
    }
    latest_releases(by_key.into_values().collect(), now_ms, RELEASE_LIMIT)
}

/// Extract bare cookie value from raw paste or `name=value;` fragment.
pub fn extract_cookie_value(raw: &str, name: &str) -> String {
    let s = raw.trim();
    let needle = format!("{name}=");
    if let Some(idx) = s.find(&needle) {
        let rest = &s[idx + needle.len()..];
        let end = rest.find(';').unwrap_or(rest.len());
        return rest[..end].trim().to_string();
    }
    s.to_string()
}

/// 1:1 port of `electron/online/appleMusic.js`: imports artists in user's Apple Music library.
pub fn import_apple_music_library_artists(raw_token: &str) -> Result<Vec<String>> {
    let user_token = extract_cookie_value(raw_token, "media-user-token");
    if user_token.is_empty() {
        return Err(anyhow!("Add your Apple Music media-user-token first."));
    }
    const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36";
    let page = http_agent()
        .get("https://music.apple.com/us/browse")
        .header("User-Agent", UA)
        .call()?
        .body_mut()
        .read_to_string()?;

    let dev_token = extract_apple_dev_token(&page, UA)
        .ok_or_else(|| anyhow!("Couldn't read Apple Music's web player token. Try again later."))?;

    let mut names = Vec::new();
    let mut next_path = Some("/v1/me/library/artists?limit=100".to_string());
    while let Some(path) = next_path {
        if names.len() >= 5000 {
            break;
        }
        let url = format!("https://amp-api.music.apple.com{path}");
        let resp = http_agent()
            .get(&url)
            .header("Authorization", &format!("Bearer {dev_token}"))
            .header("media-user-token", &user_token)
            .header("Origin", "https://music.apple.com")
            .header("User-Agent", UA)
            .header("Accept", "application/json")
            .call();
        let mut r = match resp {
            Ok(r) => r,
            Err(e) => {
                let s = e.to_string();
                if s.contains("401") || s.contains("403") {
                    return Err(anyhow!(
                        "Apple Music did not accept the media-user-token. Copy a fresh one from music.apple.com."
                    ));
                }
                return Err(anyhow!("Apple Music request failed: {e}"));
            }
        };
        let body: Value = r.body_mut().read_json()?;
        if let Some(arr) = body.get("data").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(name) = item
                    .get("attributes")
                    .and_then(|a| a.get("name"))
                    .and_then(|v| v.as_str())
                {
                    if !name.trim().is_empty() {
                        names.push(name.to_string());
                    }
                }
            }
        }
        next_path = body
            .get("next")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    Ok(names)
}

fn extract_apple_dev_token(browse_html: &str, ua: &str) -> Option<String> {
    let mut scripts = Vec::new();
    let mut rest = browse_html;
    while let Some(pos) = rest.find("/assets/index") {
        let sub = &rest[pos..];
        if let Some(end) = sub.find(".js") {
            let path = &sub[..end + 3];
            if !path.contains('"') && !path.contains('\'') && !scripts.contains(&path.to_string()) {
                scripts.push(path.to_string());
            }
            rest = &sub[end + 3..];
        } else {
            break;
        }
    }
    let now_secs = Utc::now().timestamp() as f64;
    for s_path in scripts.into_iter().take(6) {
        let url = format!("https://music.apple.com{s_path}");
        let Ok(js) = http_agent()
            .get(&url)
            .header("User-Agent", ua)
            .call()
            .and_then(|mut r| Ok(r.body_mut().read_to_string()?))
        else {
            continue;
        };
        // Find JWT containing `AMPWebPlay`
        let mut search = js.as_str();
        while let Some(ey) = search.find("eyJ") {
            let slice = &search[ey..];
            let end = slice
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.'))
                .unwrap_or(slice.len());
            let cand = &slice[..end];
            if cand.split('.').count() == 3 {
                if let Some(payload_b64) = cand.split('.').nth(1) {
                    if let Some(payload_str) = decode_base64url_utf8(payload_b64) {
                        if let Ok(v) = serde_json::from_str::<Value>(&payload_str) {
                            let iss = v.get("iss").and_then(|x| x.as_str()).unwrap_or("");
                            let exp = v.get("exp").and_then(|x| x.as_f64()).unwrap_or(now_secs + 60.0);
                            if iss == "AMPWebPlay" && exp > now_secs {
                                return Some(cand.to_string());
                            }
                        }
                    }
                }
            }
            search = &slice[end.max(3)..];
        }
    }
    None
}

fn decode_base64url_utf8(input: &str) -> Option<String> {
    let mut std_b64 = input.replace('-', "+").replace('_', "/");
    while std_b64.len() % 4 != 0 {
        std_b64.push('=');
    }
    decode_base64_utf8(&std_b64)
}

/// Imports followed artists from Spotify using the user's own `sp_dc` cookie.
pub fn import_spotify_followed_artists(raw_sp_dc: &str) -> Result<Vec<String>> {
    let sp_dc = extract_cookie_value(raw_sp_dc, "sp_dc");
    if sp_dc.is_empty() {
        return Err(anyhow!("Add your Spotify sp_dc cookie first."));
    }
    const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36";
    let tok_resp = http_agent()
        .get("https://open.spotify.com/get_access_token?reason=transport&productType=web_player")
        .header("Cookie", &format!("sp_dc={sp_dc}"))
        .header("User-Agent", UA)
        .header("Accept", "application/json")
        .call()
        .map_err(|e| anyhow!("Spotify did not accept the sp_dc cookie ({e}). Copy a fresh one from open.spotify.com."))?;
    let mut tok_resp = tok_resp;
    let tok_json: Value = tok_resp.body_mut().read_json()?;
    let access_token = tok_json
        .get("accessToken")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("Spotify did not return an access token for this sp_dc cookie."))?;

    let mut names = Vec::new();
    let mut next_url = Some("https://api.spotify.com/v1/me/following?type=artist&limit=50".to_string());
    while let Some(url) = next_url {
        if names.len() >= 5000 {
            break;
        }
        let body: Value = http_agent()
            .get(&url)
            .header("Authorization", &format!("Bearer {access_token}"))
            .header("Accept", "application/json")
            .call()?
            .body_mut()
            .read_json()?;
        let artists_obj = body.get("artists");
        if let Some(items) = artists_obj.and_then(|a| a.get("items")).and_then(|v| v.as_array()) {
            for item in items {
                if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
                    if !name.trim().is_empty() {
                        names.push(name.to_string());
                    }
                }
            }
        }
        next_url = artists_obj
            .and_then(|a| a.get("next"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(title: &str, artist: &str, date: &str, rank: usize) -> ReleaseItem {
        ReleaseItem {
            title: title.into(),
            artist: artist.into(),
            seed_artist: artist.into(),
            release_date: date.into(),
            year: date.get(..4).and_then(|y| y.parse().ok()),
            release_type: "album".into(),
            artwork_url: None,
            source: "deezer".into(),
            rank,
        }
    }

    #[test]
    fn plain_name_and_cookie_extractors_match_electron() {
        assert_eq!(plain_artist_name("Camila Moreno — Re-versión!"), "camila moreno re version");
        assert_eq!(plain_artist_name("  Tiësto  "), "tiesto");
        assert_eq!(
            extract_cookie_value("foo=1; sp_dc=ABC_123; bar=2", "sp_dc"),
            "ABC_123"
        );
        assert_eq!(
            extract_cookie_value("media-user-token=XYZ+9;", "media-user-token"),
            "XYZ+9"
        );
    }

    #[test]
    fn is_new_release_and_latest_releases_enforce_utc_rules() {
        let now_ms = parse_yyyy_mm_dd_utc_ms("2026-10-10").unwrap();
        assert!(is_new_release(&mk("Fresh", "A", "2026-10-04", 0), now_ms)); // 6 days ago
        assert!(!is_new_release(&mk("Old", "A", "2026-10-02", 0), now_ms)); // 8 days ago
        assert!(!is_new_release(&mk("YearOnly", "A", "2026", 0), now_ms));
        assert!(!is_new_release(&mk("Future", "A", "2026-10-15", 0), now_ms));

        let merged = latest_releases(
            vec![
                mk("Future", "A", "2026-10-15", 0),
                mk("Older", "A", "2025-05-01", 0),
                mk("TieB", "B", "2026-09-30", 2),
                mk("TieA", "A", "2026-09-30", 1),
                mk("TieA", "A", "2026-09-30", 5), // duplicate
            ],
            now_ms,
            100,
        );
        let titles: Vec<&str> = merged.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, vec!["TieA", "TieB", "Older"]);
        assert_eq!(format_release_date_utc("2026-09-30", None), "Sep 30, 2026");
        assert_eq!(format_ago(now_ms - 30_000, now_ms), "Just now");
        assert_eq!(format_ago(now_ms - 12 * 60_000, now_ms), "12 min ago");
        assert_eq!(format_ago(now_ms - 3 * 3600_000, now_ms), "3 h ago");
    }
}
