use crate::model::{LyricLine, LyricWord, LyricsDocument, Track};
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::ItemKey;
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsProvider {
    Auto,
    BiniLyrics,
    BetterLyrics,
    LyricsPlus,
    Unison,
    Kugou,
    LrcLib,
    LyricsOvh,
}

impl LyricsProvider {
    pub const ALL: [Self; 8] = [
        Self::Auto,
        Self::BiniLyrics,
        Self::BetterLyrics,
        Self::LyricsPlus,
        Self::Unison,
        Self::Kugou,
        Self::LrcLib,
        Self::LyricsOvh,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::BiniLyrics => "BiniLyrics",
            Self::BetterLyrics => "BetterLyrics",
            Self::LyricsPlus => "LyricsPlus",
            Self::Unison => "Unison",
            Self::Kugou => "KuGou",
            Self::LrcLib => "LRCLIB",
            Self::LyricsOvh => "lyrics.ovh",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LrcLibCandidate {
    pub track_name: String,
    pub artist_name: String,
    pub album_name: String,
    pub duration_secs: f64,
    pub synced_lyrics: Option<String>,
    pub plain_lyrics: Option<String>,
}

/// Load local lyrics from embedded audio tags, sidecar `.ttml`/`.lrc`, or Lokal's SQLite cache.
pub fn load_local_lyrics(track: &Track, cached_db: Option<(String, String)>) -> Option<LyricsDocument> {
    let audio_path = Path::new(&track.file_path);

    // 1. Sidecar .ttml or .lrc next to audio file
    for ext in ["ttml", "lrc"] {
        let sidecar = audio_path.with_extension(ext);
        if sidecar.exists() {
            if let Ok(raw) = std::fs::read_to_string(&sidecar) {
                if let Some(doc) = parse_lyrics(&raw, &format!("Sidecar .{ext}")) {
                    return Some(doc);
                }
            }
        }
    }

    // 2. Embedded lyrics inside audio file tags (ID3 USLT, Vorbis LYRICS, MP4 ©lyr)
    if audio_path.exists() {
        if let Some(embedded) = read_embedded_lyrics(audio_path) {
            if let Some(doc) = parse_lyrics(&embedded, "Embedded Tag") {
                return Some(doc);
            }
        }
    }

    // 3. Lokal SQLite lyrics_cache
    if let Some((raw, source)) = cached_db {
        if let Some(doc) = parse_lyrics(&raw, &source) {
            return Some(doc);
        }
    }

    None
}

fn read_embedded_lyrics(path: &Path) -> Option<String> {
    let tagged = Probe::open(path).ok()?.guess_file_type().ok()?.read().ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let val = tag.get_string(ItemKey::Lyrics)?;
    let trimmed = val.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Fetch lyrics online using Lokal's multi-provider cascade (prioritizing syllable/word-synced sources).
pub fn fetch_online_lyrics(track: &Track, provider: LyricsProvider) -> Option<(LyricsDocument, String)> {
    match provider {
        LyricsProvider::BiniLyrics => fetch_bini_lyrics(track),
        LyricsProvider::BetterLyrics => fetch_better_lyrics(track),
        LyricsProvider::LyricsPlus => fetch_lyrics_plus(track),
        LyricsProvider::Unison => fetch_unison_lyrics(track),
        LyricsProvider::Kugou => fetch_kugou_lyrics(track),
        LyricsProvider::LrcLib => fetch_lrclib(track),
        LyricsProvider::LyricsOvh => fetch_lyrics_ovh(track),
        LyricsProvider::Auto => fetch_bini_lyrics(track)
            .or_else(|| fetch_better_lyrics(track))
            .or_else(|| fetch_lyrics_plus(track))
            .or_else(|| fetch_unison_lyrics(track))
            .or_else(|| fetch_lrclib(track))
            .or_else(|| fetch_kugou_lyrics(track))
            .or_else(|| fetch_lyrics_ovh(track)),
    }
}

/// Manual LRCLIB search drawer helper matching Electron's `LyricsSearchDrawer.jsx`.
pub fn search_lrclib_candidates(title: &str, artist: &str) -> Vec<LrcLibCandidate> {
    if title.trim().is_empty() && artist.trim().is_empty() {
        return Vec::new();
    }
    let url = format!(
        "https://lrclib.net/api/search?track_name={}&artist_name={}",
        url_encode(title),
        url_encode(artist)
    );
    let Ok(mut resp) = http_agent()
        .get(&url)
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
    else {
        return Vec::new();
    };
    let Ok(items) = resp.body_mut().read_json::<Vec<serde_json::Value>>() else {
        return Vec::new();
    };
    items
        .into_iter()
        .take(25)
        .filter_map(|v| {
            Some(LrcLibCandidate {
                track_name: v.get("trackName")?.as_str()?.to_string(),
                artist_name: v.get("artistName").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                album_name: v.get("albumName").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                duration_secs: v.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0),
                synced_lyrics: v.get("syncedLyrics").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()).map(str::to_string),
                plain_lyrics: v.get("plainLyrics").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()).map(str::to_string),
            })
        })
        .collect()
}

/// Export any `LyricsDocument` to standard LRC / Enhanced LRC text.
pub fn export_lyrics_lrc(doc: &LyricsDocument) -> String {
    let mut out = String::new();
    for line in &doc.lines {
        if let Some(t) = line.time_secs {
            let mins = (t / 60.0).floor() as u64;
            let secs = t - (mins as f64) * 60.0;
            if line.words.len() > 1 {
                out.push_str(&format!("[{mins:02}:{secs:05.2}]"));
                for (i, w) in line.words.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    let wm = (w.start_secs / 60.0).floor() as u64;
                    let ws = w.start_secs - (wm as f64) * 60.0;
                    out.push_str(&format!("<{wm:02}:{ws:05.2}>{}", w.text.trim()));
                }
                out.push('\n');
            } else {
                out.push_str(&format!("[{mins:02}:{secs:05.2}]{}\n", line.text));
            }
        } else {
            out.push_str(&line.text);
            out.push('\n');
        }
    }
    out
}

fn fetch_bini_lyrics(track: &Track) -> Option<(LyricsDocument, String)> {
    let url = format!(
        "https://lyrics-api.binimum.org/?track={}&artist={}&duration={}",
        url_encode(&track.title),
        url_encode(&track.artist),
        track.duration_secs.round() as u64
    );
    let mut resp = http_agent()
        .get(&url)
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
        .ok()?;
    let json: serde_json::Value = resp.body_mut().read_json().ok()?;
    let results = json.get("results")?.as_array()?;
    let dur = track.duration_secs;
    let best = results
        .iter()
        .filter_map(|hit| {
            let lyrics_url = hit.get("lyricsUrl")?.as_str()?;
            let h_dur = hit.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let mut score = 0i32;
            if dur > 0.0 && h_dur > 0.0 {
                let diff = (h_dur - dur).abs();
                if diff <= 2.0 {
                    score += 4;
                } else if diff <= 6.0 {
                    score += 2;
                } else if diff > 15.0 {
                    score -= 5;
                }
            }
            match hit.get("timing_type").and_then(|v| v.as_str()).unwrap_or("") {
                "word" => score += 4,
                "line" => score += 1,
                _ => {}
            }
            Some((score, lyrics_url))
        })
        .max_by_key(|(s, _)| *s)?;
    if best.0 < 0 {
        return None;
    }
    let ttml = http_agent()
        .get(best.1)
        .header("Accept", "application/ttml+xml, text/xml, */*")
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
        .ok()?
        .body_mut()
        .read_to_string()
        .ok()?;
    let doc = parse_lyrics(&ttml, "BiniLyrics")?;
    Some((doc, ttml))
}

fn fetch_unison_lyrics(track: &Track) -> Option<(LyricsDocument, String)> {
    let url = format!(
        "https://unison.boidu.dev/lyrics?song={}&artist={}&album={}&duration={}",
        url_encode(&track.title),
        url_encode(&track.artist),
        url_encode(&track.album),
        track.duration_secs.round() as u64
    );
    let mut resp = http_agent()
        .get(&url)
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
        .ok()?;
    let body: serde_json::Value = resp.body_mut().read_json().ok()?;
    if !body.get("success").and_then(|v| v.as_bool()).unwrap_or(false) {
        return None;
    }
    let raw = body.get("data")?.get("lyrics")?.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let doc = parse_lyrics(raw, "Unison")?;
    Some((doc, raw.to_string()))
}

fn fetch_kugou_lyrics(track: &Track) -> Option<(LyricsDocument, String)> {
    let dur = track.duration_secs.round() as i64;
    let kw = format!("{} - {}", track.artist, track.title);
    let search_url = format!(
        "https://lyrics.kugou.com/search?ver=1&man=yes&client=pc&keyword={}&duration={}",
        url_encode(&kw),
        (dur.max(0) * 1000)
    );
    let search: serde_json::Value = http_agent()
        .get(&search_url)
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
        .ok()?
        .body_mut()
        .read_json()
        .ok()?;
    let cands = search.get("candidates")?.as_array()?;
    let cand = cands.iter().find(|c| {
        let cd = c.get("duration").and_then(|v| v.as_i64()).unwrap_or(0) / 1000;
        dur <= 0 || cd <= 0 || (cd - dur).abs() <= 8
    })?;
    let id = cand.get("id")?.as_str().or_else(|| cand.get("id").and_then(|v| v.as_i64()).map(|_| ""))?;
    let id_str = if id.is_empty() {
        cand.get("id")?.as_i64()?.to_string()
    } else {
        id.to_string()
    };
    let key = cand.get("accesskey")?.as_str()?;
    let dl_url = format!(
        "https://lyrics.kugou.com/download?fmt=lrc&charset=utf8&client=pc&ver=1&id={id_str}&accesskey={key}"
    );
    let dl: serde_json::Value = http_agent()
        .get(&dl_url)
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
        .ok()?
        .body_mut()
        .read_json()
        .ok()?;
    let b64 = dl.get("content")?.as_str()?;
    let decoded = decode_base64_utf8(b64)?;
    let doc = parse_lyrics(&decoded, "KuGou")?;
    Some((doc, decoded))
}

pub fn decode_base64_utf8(input: &str) -> Option<String> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() < 2 {
            break;
        }
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk.len() >= 3 && chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk.len() >= 4 && chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Parse Lokal Private JSON v1 lyrics (`{"lokal":1,"sync":"line|word","lines":[...]}`).
pub fn parse_lokal_json_lyrics(raw: &str, fallback_source: &str) -> Option<LyricsDocument> {
    let v: serde_json::Value = serde_json::from_str(raw.trim()).ok()?;
    if v.get("lokal").and_then(|x| x.as_i64()) != Some(1) {
        return None;
    }
    let source = v
        .get("source")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_source)
        .to_string();
    let items = v.get("lines")?.as_array()?;
    let mut lines = Vec::new();
    let mut any_synced = false;
    let mut any_word = false;

    for item in items {
        let t = item.get("t").and_then(|x| x.as_f64());
        let text = item.get("x").and_then(|x| x.as_str()).unwrap_or("").trim();
        let is_bg = item.get("bg").and_then(|x| x.as_bool()).unwrap_or(false)
            || item.get("role").and_then(|x| x.as_str()) == Some("bg");
        if t.is_some() {
            any_synced = true;
        }
        let mut words = Vec::new();
        if let Some(ws) = item.get("w").and_then(|x| x.as_array()) {
            for w in ws {
                let wt = w.get("t").and_then(|x| x.as_f64());
                let we = w.get("e").and_then(|x| x.as_f64());
                let wx = w.get("x").and_then(|x| x.as_str()).unwrap_or("");
                if let (Some(start_secs), false) = (wt, wx.is_empty()) {
                    words.push(LyricWord {
                        start_secs,
                        end_secs: we,
                        text: wx.to_string(),
                    });
                }
            }
            if !words.is_empty() {
                any_word = true;
            }
        }
        if !text.is_empty() || !words.is_empty() {
            lines.push(LyricLine {
                time_secs: t.or_else(|| words.first().map(|w| w.start_secs)),
                text: if text.is_empty() {
                    words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
                } else {
                    text.to_string()
                },
                words,
                is_background: is_bg,
            });
        }
    }

    if lines.is_empty() {
        return None;
    }
    Some(LyricsDocument {
        source,
        synced: any_synced,
        word_synced: any_word,
        lines,
    })
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(6)))
        .build()
        .new_agent()
}

#[derive(Debug, Deserialize)]
struct BetterLyricsResp {
    ttml: Option<String>,
}

fn fetch_better_lyrics(track: &Track) -> Option<(LyricsDocument, String)> {
    let url = format!(
        "https://lyrics-api.boidu.dev/getLyrics?s={}&a={}&al={}&d={}",
        url_encode(&track.title),
        url_encode(&track.artist),
        url_encode(&track.album),
        track.duration_secs.round() as u64
    );
    let mut resp = http_agent()
        .get(&url)
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
        .ok()?;
    let body: BetterLyricsResp = resp.body_mut().read_json().ok()?;
    let ttml = body.ttml.filter(|s| !s.trim().is_empty())?;
    let doc = parse_lyrics(&ttml, "BetterLyrics")?;
    Some((doc, ttml))
}

const LYRICS_PLUS_MIRRORS: &[&str] = &[
    "https://lyricsplus.binimum.org",
    "https://lyricsplus.atomix.one",
    "https://lyricsplus.prjktla.workers.dev",
];

#[derive(Debug, Deserialize)]
struct LpResp {
    lyrics: Option<Vec<LpLine>>,
}

#[derive(Debug, Deserialize)]
struct LpLine {
    time: Option<u64>,
    text: Option<String>,
    syllabus: Option<Vec<LpSyllable>>,
}

#[derive(Debug, Deserialize)]
struct LpSyllable {
    time: Option<u64>,
    duration: Option<u64>,
    text: Option<String>,
}

fn fetch_lyrics_plus(track: &Track) -> Option<(LyricsDocument, String)> {
    let agent = http_agent();
    for base in LYRICS_PLUS_MIRRORS {
        let url = format!(
            "{base}/v2/lyrics/get?title={}&artist={}&album={}&duration={}",
            url_encode(&track.title),
            url_encode(&track.artist),
            url_encode(&track.album),
            track.duration_secs.round() as u64
        );
        let Ok(mut resp) = agent.get(&url).header("User-Agent", "Lokal-Rust/2.0").call() else {
            continue;
        };
        let Ok(parsed) = resp.body_mut().read_json::<LpResp>() else {
            continue;
        };
        let Some(items) = parsed.lyrics else { continue };
        let mut lines = Vec::new();
        let mut raw_elrc = String::new();
        let mut any_word = false;

        for item in items {
            let start_secs = item.time.map(|ms| ms as f64 / 1000.0);
            let mut words = Vec::new();
            if let Some(syls) = item.syllabus {
                for s in syls {
                    if let (Some(ms), Some(txt)) = (s.time, s.text) {
                        if !txt.is_empty() {
                            any_word = true;
                            let st = ms as f64 / 1000.0;
                            let end = s.duration.map(|d| (ms + d) as f64 / 1000.0);
                            words.push(LyricWord {
                                start_secs: st,
                                end_secs: end,
                                text: txt,
                            });
                        }
                    }
                }
            }
            let text = item
                .text
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| words.iter().map(|w| w.text.as_str()).collect::<String>());
            if text.trim().is_empty() {
                continue;
            }
            if let Some(st) = start_secs {
                let mins = (st / 60.0).floor() as u64;
                let rem = st - (mins as f64 * 60.0);
                raw_elrc.push_str(&format!("[{mins:02}:{rem:05.2}]"));
                if !words.is_empty() {
                    for w in &words {
                        let wm = (w.start_secs / 60.0).floor() as u64;
                        let wr = w.start_secs - (wm as f64 * 60.0);
                        raw_elrc.push_str(&format!("<{wm:02}:{wr:05.2}>{}", w.text));
                    }
                } else {
                    raw_elrc.push_str(&text);
                }
                raw_elrc.push('\n');
            }
            lines.push(LyricLine {
                time_secs: start_secs,
                text: text.trim().to_string(),
                words,
                is_background: false,
            });
        }
        if !lines.is_empty() {
            return Some((
                LyricsDocument {
                    source: "LyricsPlus".into(),
                    synced: lines.iter().any(|l| l.time_secs.is_some()),
                    word_synced: any_word,
                    lines,
                },
                raw_elrc,
            ));
        }
    }
    None
}

#[derive(Debug, Deserialize)]
struct LrcLibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
}

pub fn fetch_lrclib(track: &Track) -> Option<(LyricsDocument, String)> {
    let url = format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}&album_name={}&duration={}",
        url_encode(&track.artist),
        url_encode(&track.title),
        url_encode(&track.album),
        track.duration_secs.round() as u64
    );

    let mut resp = http_agent()
        .get(&url)
        .header("User-Agent", "Lokal-Rust/2.0 (https://github.com/lokal-music/desktop)")
        .call()
        .ok()?;
    let payload: LrcLibResponse = resp.body_mut().read_json().ok()?;

    if let Some(synced) = payload.synced_lyrics.filter(|s| !s.trim().is_empty()) {
        if let Some(doc) = parse_lyrics(&synced, "LRCLIB") {
            return Some((doc, synced));
        }
    }
    if let Some(plain) = payload.plain_lyrics.filter(|s| !s.trim().is_empty()) {
        if let Some(doc) = parse_lyrics(&plain, "LRCLIB (Plain)") {
            return Some((doc, plain));
        }
    }
    None
}

#[derive(Debug, Deserialize)]
struct LyricsOvhResp {
    lyrics: Option<String>,
}

fn fetch_lyrics_ovh(track: &Track) -> Option<(LyricsDocument, String)> {
    let url = format!(
        "https://api.lyrics.ovh/v1/{}/{}",
        url_encode(&track.artist),
        url_encode(&track.title)
    );
    let mut resp = http_agent()
        .get(&url)
        .header("User-Agent", "Lokal-Rust/2.0")
        .call()
        .ok()?;
    let payload: LyricsOvhResp = resp.body_mut().read_json().ok()?;
    let raw = payload.lyrics.filter(|s| !s.trim().is_empty())?;
    let doc = parse_lyrics(&raw, "lyrics.ovh")?;
    Some((doc, raw))
}

/// Parse standard LRC, Enhanced LRC (`<mm:ss.xx>` word timings), TTML XML (including word `<span>`s), or plain text.
pub fn parse_lyrics(raw: &str, source: &str) -> Option<LyricsDocument> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.starts_with('{') && trimmed.contains("\"lokal\"") {
        if let Some(doc) = parse_lokal_json_lyrics(trimmed, source) {
            return Some(doc);
        }
    }

    if trimmed.starts_with('<') && (trimmed.contains("<tt") || trimmed.contains("<p ")) {
        if let Some(doc) = parse_ttml(trimmed, source) {
            return Some(doc);
        }
    }

    let mut lines = Vec::new();
    let mut any_synced = false;
    let mut any_word_synced = false;

    for raw_line in trimmed.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            if let Some((timestamps, rest)) = extract_lrc_timestamps(line) {
                any_synced = true;
                let (clean_text, words) = parse_enhanced_words(rest);
                if !words.is_empty() {
                    any_word_synced = true;
                }
                let text = strip_voice_prefix(&clean_text);
                if text.is_empty() {
                    continue;
                }
                for ts in timestamps {
                    lines.push(LyricLine {
                        time_secs: Some(ts),
                        text: text.clone(),
                        words: words.clone(),
                        is_background: false,
                    });
                }
                continue;
            }
            if is_lrc_metadata_tag(line) {
                continue;
            }
        }
        lines.push(LyricLine {
            time_secs: None,
            text: line.to_string(),
            words: Vec::new(),
            is_background: false,
        });
    }

    if lines.is_empty() {
        return None;
    }

    if any_synced {
        lines.sort_by(|a, b| {
            a.time_secs
                .unwrap_or(f64::MAX)
                .total_cmp(&b.time_secs.unwrap_or(f64::MAX))
        });
    }

    Some(LyricsDocument {
        source: source.to_string(),
        synced: any_synced,
        word_synced: any_word_synced,
        lines,
    })
}

pub fn active_line_index(doc: &LyricsDocument, position_secs: f64) -> Option<usize> {
    if !doc.synced || doc.lines.is_empty() {
        return None;
    }
    let mut active = None;
    for (idx, line) in doc.lines.iter().enumerate() {
        if let Some(t) = line.time_secs {
            if position_secs + 0.08 >= t {
                active = Some(idx);
            } else {
                break;
            }
        }
    }
    active
}

fn extract_lrc_timestamps(mut line: &str) -> Option<(Vec<f64>, &str)> {
    let mut timestamps = Vec::new();
    while line.starts_with('[') {
        let end = line.find(']')?;
        let inner = &line[1..end];
        if let Some(secs) = parse_timestamp(inner) {
            timestamps.push(secs);
            line = &line[end + 1..];
        } else {
            break;
        }
    }
    if timestamps.is_empty() {
        None
    } else {
        Some((timestamps, line.trim()))
    }
}

fn is_lrc_metadata_tag(line: &str) -> bool {
    if let (Some(colon), Some(end)) = (line.find(':'), line.find(']')) {
        if colon < end {
            let key = &line[1..colon];
            return key.chars().all(|c| c.is_ascii_alphabetic()) && !key.is_empty();
        }
    }
    false
}

fn parse_enhanced_words(rest: &str) -> (String, Vec<LyricWord>) {
    if !rest.contains('<') {
        return (rest.to_string(), Vec::new());
    }
    let mut words = Vec::new();
    let mut plain = String::new();
    let mut cursor = rest;

    while let Some(lt) = cursor.find('<') {
        let before = &cursor[..lt];
        if !before.trim().is_empty() && words.is_empty() {
            plain.push_str(before);
        }
        let after_lt = &cursor[lt + 1..];
        let Some(gt) = after_lt.find('>') else {
            plain.push_str(cursor);
            break;
        };
        let ts_str = &after_lt[..gt];
        if let Some(start_secs) = parse_timestamp(ts_str) {
            cursor = &after_lt[gt + 1..];
            let next_lt = cursor.find('<').unwrap_or(cursor.len());
            let chunk = &cursor[..next_lt];
            if !chunk.is_empty() {
                plain.push_str(chunk);
                words.push(LyricWord {
                    start_secs,
                    end_secs: None,
                    text: chunk.to_string(),
                });
            }
            cursor = &cursor[next_lt..];
        } else {
            plain.push_str(&cursor[..lt + gt + 2]);
            cursor = &after_lt[gt + 1..];
        }
    }

    for i in 0..words.len().saturating_sub(1) {
        words[i].end_secs = Some(words[i + 1].start_secs);
    }

    if words.is_empty() {
        (rest.to_string(), Vec::new())
    } else {
        (plain.trim().to_string(), words)
    }
}

fn parse_ttml(xml: &str, source: &str) -> Option<LyricsDocument> {
    let mut lines = Vec::new();
    let mut any_word = false;
    let mut cursor = xml;
    while let Some(p_start) = cursor.find("<p ") {
        let rest = &cursor[p_start..];
        let Some(tag_end) = rest.find('>') else { break };
        let attrs = &rest[..tag_end];
        let after_open = &rest[tag_end + 1..];
        let Some(close_idx) = after_open.find("</p>") else { break };
        let body = &after_open[..close_idx];
        cursor = &after_open[close_idx + 4..];

        let begin = extract_xml_attr(attrs, "begin").and_then(parse_timestamp);
        let words = parse_ttml_spans(body);
        if !words.is_empty() {
            any_word = true;
        }
        let text = strip_xml_tags(body);
        let text = text.trim();
        if !text.is_empty() {
            lines.push(LyricLine {
                time_secs: begin.or_else(|| words.first().map(|w| w.start_secs)),
                text: text.to_string(),
                words,
                is_background: attrs.contains("x-bg"),
            });
        }
    }
    if lines.is_empty() {
        return None;
    }
    let synced = lines.iter().any(|l| l.time_secs.is_some());
    Some(LyricsDocument {
        source: source.to_string(),
        synced,
        word_synced: any_word,
        lines,
    })
}

fn parse_ttml_spans(body: &str) -> Vec<LyricWord> {
    let mut words = Vec::new();
    let mut cursor = body;
    while let Some(s_start) = cursor.find("<span ") {
        let rest = &cursor[s_start..];
        let Some(tag_end) = rest.find('>') else { break };
        let attrs = &rest[..tag_end];
        let after_open = &rest[tag_end + 1..];
        let Some(close_idx) = after_open.find("</span>") else { break };
        let inner = &after_open[..close_idx];
        cursor = &after_open[close_idx + 7..];

        if let Some(start_secs) = extract_xml_attr(attrs, "begin").and_then(parse_timestamp) {
            let end_secs = extract_xml_attr(attrs, "end").and_then(parse_timestamp);
            let txt = strip_xml_tags(inner);
            if !txt.trim().is_empty() {
                words.push(LyricWord {
                    start_secs,
                    end_secs,
                    text: txt,
                });
            }
        }
    }
    words
}

fn extract_xml_attr<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("{key}=\"");
    let start = attrs.find(&pat)? + pat.len();
    let rest = &attrs[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn strip_xml_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn strip_voice_prefix(text: &str) -> String {
    let trimmed = text.trim();
    for prefix in ["v1:", "v2:", "v3:", "bg:"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.trim().to_string();
        }
    }
    trimmed.to_string()
}

pub fn parse_timestamp(raw: &str) -> Option<f64> {
    let s = raw.trim().trim_end_matches('s');
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        1 => parts[0].parse::<f64>().ok(),
        2 => {
            let mins = parts[0].parse::<f64>().ok()?;
            let secs = parts[1].parse::<f64>().ok()?;
            Some(mins * 60.0 + secs)
        }
        3 => {
            let hours = parts[0].parse::<f64>().ok()?;
            let mins = parts[1].parse::<f64>().ok()?;
            let secs = parts[2].parse::<f64>().ok()?;
            Some(hours * 3600.0 + mins * 60.0 + secs)
        }
        _ => None,
    }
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
    fn parses_lokal_private_json_v1_with_adlibs_and_words() {
        let raw = r#"{"lokal":1,"sync":"word","source":"binilyrics","lines":[{"t":10.2,"x":"You keep on takin'","w":[{"t":10.2,"e":10.6,"x":"You"},{"t":10.7,"e":11.1,"x":"keep"}]},{"t":14.0,"x":"(yeah)","bg":true}]}"#;
        let doc = parse_lyrics(raw, "Fallback").expect("should parse lokal json v1");
        assert_eq!(doc.source, "binilyrics");
        assert!(doc.synced);
        assert!(doc.word_synced);
        assert_eq!(doc.lines.len(), 2);
        assert_eq!(doc.lines[0].words.len(), 2);
        assert!(doc.lines[1].is_background);

        let lrc = export_lyrics_lrc(&doc);
        assert!(lrc.contains("[00:10.20]"));
        assert!(lrc.contains("<00:10.20>You"));
    }

    #[test]
    fn decodes_kugou_base64_utf8() {
        let decoded = decode_base64_utf8("WzAwOjAxLjAwXUhpbGxvCg==").expect("base64");
        assert!(decoded.contains("[00:01.00]Hillo"));
    }
}
