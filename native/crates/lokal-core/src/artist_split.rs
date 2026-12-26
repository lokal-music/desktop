//! Multi-artist credit splitting preserving protected names (1:1 `electron/artistSplit.js`).

use std::collections::HashSet;

pub const DEFAULT_KEEP_COMMA_ARTISTS: &[&str] = &[
    "tyler, the creator",
    "earth, wind & fire",
    "crosby, stills & nash",
    "crosby, stills, nash & young",
    "simon & garfunkel",
    "emerson, lake & palmer",
    "syd barrett",
    "pete & bas",
    "pe & ne",
    "ac/dc",
];

/// Splits a raw artist string like `"KAYTRANADA, Kali Uchis (feat. Anderson .Paak)"`
/// into individual clickable artist names while keeping `"Tyler, the Creator"`,
/// `"AC/DC"`, `"Earth, Wind & Fire"`, and any user-configured protected names intact.
pub fn split_artist_credits(raw: &str, extra_keep: &[String]) -> Vec<String> {
    let input = raw.trim();
    if input.is_empty() {
        return Vec::new();
    }

    let mut keep: Vec<String> = DEFAULT_KEEP_COMMA_ARTISTS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    for k in extra_keep {
        let lower = k.trim().to_ascii_lowercase();
        if !lower.is_empty() && !keep.contains(&lower) {
            keep.push(lower);
        }
    }
    keep.sort_by(|a, b| b.len().cmp(&a.len()));

    // Protect kept names using private-use placeholders so separators inside them don't split.
    let mut protected = input.to_string();
    let mut restored: Vec<String> = Vec::new();
    for known in &keep {
        let mut search_from = 0usize;
        loop {
            let lower = protected.to_ascii_lowercase();
            let Some(rel) = lower[search_from..].find(known.as_str()) else {
                break;
            };
            let start = search_from + rel;
            let end = start + known.len();
            if end > protected.len() {
                break;
            }
            let prev_ok = protected[..start]
                .chars()
                .next_back()
                .map(|c| !c.is_alphanumeric())
                .unwrap_or(true);
            let next_ok = protected[end..]
                .chars()
                .next()
                .map(|c| !c.is_alphanumeric())
                .unwrap_or(true);
            if !prev_ok || !next_ok {
                search_from = start + 1;
                if search_from >= protected.len() {
                    break;
                }
                continue;
            }
            let marker = format!("\u{E000}{}\u{E001}", restored.len());
            restored.push(protected[start..end].to_string());
            protected.replace_range(start..end, &marker);
            search_from = start + marker.len();
        }
    }

    // Extract featured credits inside (...) or [...]
    let mut parts: Vec<String> = Vec::new();
    let mut main = String::with_capacity(protected.len());
    let chars: Vec<char> = protected.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '(' || ch == '[' {
            let close = if ch == '(' { ')' } else { ']' };
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == close) {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let inner_trim = inner.trim();
                let lower = inner_trim.to_ascii_lowercase();
                let extracted = ["feat. ", "feat ", "ft. ", "ft ", "featuring ", "prod. by ", "prod by ", "remix by ", "remixed by "]
                    .iter()
                    .find_map(|p| lower.strip_prefix(p).map(|_| inner_trim[p.len()..].trim().to_string()));
                if let Some(feat) = extracted {
                    if !feat.is_empty() {
                        parts.push(feat);
                    }
                    main.push(' ');
                    i += rel_end + 2;
                    continue;
                }
                if matches!(lower.as_str(), "remix" | "edit" | "mix" | "live" | "instrumental" | "acoustic" | "radio edit" | "extended mix") {
                    main.push(' ');
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        main.push(ch);
        i += 1;
    }

    let mut raw_segments = vec![main];
    raw_segments.extend(parts);

    let mut split_list: Vec<String> = Vec::new();
    for seg in raw_segments {
        for sub in split_by_separators(&seg) {
            let mut s = sub;
            for (idx, orig) in restored.iter().enumerate() {
                let marker = format!("\u{E000}{idx}\u{E001}");
                if s.contains(&marker) {
                    s = s.replace(&marker, orig);
                }
            }
            let cleaned = s.trim();
            if !cleaned.is_empty() {
                split_list.push(cleaned.to_string());
            }
        }
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for name in split_list {
        let key = name.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(name);
        }
    }
    if out.is_empty() {
        vec![input.to_string()]
    } else {
        out
    }
}

fn split_by_separators(seg: &str) -> Vec<String> {
    let mut chunks = vec![seg.to_string()];
    // Split on ; / \ and bare feat./ft./featuring
    for sep in [";", "/", "\\", " feat. ", " feat ", " ft. ", " ft ", " featuring ", " & ", " x ", " vs. ", " vs "] {
        let mut next = Vec::new();
        for c in chunks {
            let lower = c.to_ascii_lowercase();
            if let Some(_) = lower.find(sep) {
                let mut pieces = Vec::new();
                let mut cursor = 0usize;
                while let Some(rel) = lower[cursor..].find(sep) {
                    let pos = cursor + rel;
                    pieces.push(c[cursor..pos].trim().to_string());
                    cursor = pos + sep.len();
                }
                pieces.push(c[cursor..].trim().to_string());
                // Avoid splitting stylized names like "h x m x d" into single letters.
                if (sep == " & " || sep == " x ") && pieces.iter().any(|p| p.chars().count() < 2) {
                    next.push(c);
                } else {
                    next.extend(pieces.into_iter().filter(|p| !p.is_empty()));
                }
            } else {
                next.push(c);
            }
        }
        chunks = next;
    }

    // Split on commas except before digits ("10,000 Maniacs") or lower-case articles (", the ").
    let mut out = Vec::new();
    for c in chunks {
        let mut start = 0usize;
        let bytes = c.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b',' {
                let after = c[i + 1..].trim_start();
                let skip = after.chars().next().map(|ch| ch.is_ascii_digit()).unwrap_or(false)
                    || after.starts_with("the ")
                    || after.starts_with("and ")
                    || after.starts_with("of ")
                    || after.starts_with("a ")
                    || after.starts_with("an ");
                if !skip {
                    let part = c[start..i].trim();
                    if !part.is_empty() {
                        out.push(part.to_string());
                    }
                    start = i + 1;
                }
            }
            i += 1;
        }
        let tail = c[start..].trim();
        if !tail.is_empty() {
            out.push(tail.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_multi_artists_while_keeping_protected_names() {
        assert_eq!(
            split_artist_credits("KAYTRANADA, Kali Uchis", &[]),
            vec!["KAYTRANADA", "Kali Uchis"]
        );
        assert_eq!(
            split_artist_credits("Tyler, the Creator (feat. Frank Ocean)", &[]),
            vec!["Tyler, the Creator", "Frank Ocean"]
        );
        assert_eq!(split_artist_credits("AC/DC", &[]), vec!["AC/DC"]);
        assert_eq!(
            split_artist_credits("Earth, Wind & Fire & Pharrell", &[]),
            vec!["Earth, Wind & Fire", "Pharrell"]
        );
    }
}
