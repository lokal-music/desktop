use crate::model::{LyricLine, LyricWord, LyricsDocument, Track};
use serde::Deserialize;
use std::path::Path;

/// Load local lyrics from sidecar `.lrc` / `.ttml` next to the audio file, or from cached raw content.
pub fn load_local_lyrics(track: &Track, cached_db: Option<(String, String)>) -> Option<LyricsDocument> {
    let audio_path = Path::new(&track.file_path);

    // 1. Sidecar .lrc or .ttml next to audio file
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

    // 2. Lokal SQLite lyrics_cache
    if let Some((raw, source)) = cached_db {
        if let Some(doc) = parse_lyrics(&raw, &source) {
            return Some(doc);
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

/// Optional live LRCLIB lookup (cleanly times out and returns None if offline).
pub fn fetch_lrclib(track: &Track) -> Option<(LyricsDocument, String)> {
    let url = format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}&album_name={}&duration={}",
        url_encode(&track.artist),
        url_encode(&track.title),
        url_encode(&track.album),
        track.duration_secs.round() as u64
    );

    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(6)))
        .build()
        .new_agent();

    let mut resp = agent
        .get(&url)
        .header("User-Agent", "Lokal-Rust-Alpha/2.0 (https://github.com/lokal-music/desktop)")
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

/// Parse standard LRC, Enhanced LRC (`<mm:ss.xx>` word timings), TTML XML, or plain text lyrics.
pub fn parse_lyrics(raw: &str, source: &str) -> Option<LyricsDocument> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.starts_with('<') && (trimmed.contains("<tt") || trimmed.contains("<p ")) {
        if let Some(doc) = parse_ttml(trimmed, source) {
            return Some(doc);
        }
    }

    // Try LRC / Enhanced LRC
    let mut lines = Vec::new();
    let mut any_synced = false;
    let mut any_word_synced = false;

    for raw_line in trimmed.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        // Skip metadata tags like [ar:...], [ti:...], [al:...]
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
        let text = strip_xml_tags(body);
        let text = text.trim();
        if !text.is_empty() {
            lines.push(LyricLine {
                time_secs: begin,
                text: text.to_string(),
                words: Vec::new(),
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
        word_synced: false,
        lines,
    })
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
    // Strip Apple Music / ELRC voice markers like "v1:", "v2:", "bg:"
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
