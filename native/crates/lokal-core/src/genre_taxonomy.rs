//! Genre taxonomy grouping (1:1 port of `electron/genreList.js` using
//! `electron/genreTaxonomy.json`) and semantic chromatic palette
//! (1:1 port of `src/genrePalette.js`).

use crate::model::RgbColor;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const GENRE_TAXONOMY_JSON: &str = include_str!("../../../../electron/genreTaxonomy.json");

pub const OTHER_GENRE: &str = "Other";
pub const OTHER_KEY: &str = "other";
pub const MIN_GENRE_TRACKS: usize = 2;

#[derive(Debug, Clone, Copy)]
pub struct GenreTone {
    pub base: RgbColor,
    pub highlight: RgbColor,
    pub icon: &'static str,
    pub italic: bool,
}

const fn hex_rgb(hex: u32) -> RgbColor {
    RgbColor {
        r: ((hex >> 16) & 0xFF) as u8,
        g: ((hex >> 8) & 0xFF) as u8,
        b: (hex & 0xFF) as u8,
    }
}

pub const GENRE_TONES: [GenreTone; 12] = [
    GenreTone { base: hex_rgb(0x503787), highlight: hex_rgb(0x8260D1), icon: "graphic_eq", italic: false },
    GenreTone { base: hex_rgb(0x866011), highlight: hex_rgb(0x966B18), icon: "music_note", italic: false },
    GenreTone { base: hex_rgb(0x23503D), highlight: hex_rgb(0x307755), icon: "album", italic: true },
    GenreTone { base: hex_rgb(0x075B79), highlight: hex_rgb(0x116C8F), icon: "audiotrack", italic: false },
    GenreTone { base: hex_rgb(0x713B55), highlight: hex_rgb(0xA45D7F), icon: "music_video", italic: true },
    GenreTone { base: hex_rgb(0x514F80), highlight: hex_rgb(0x5E68A0), icon: "piano", italic: false },
    GenreTone { base: hex_rgb(0x854D28), highlight: hex_rgb(0x985C35), icon: "headphones", italic: false },
    GenreTone { base: hex_rgb(0x22586B), highlight: hex_rgb(0x28748A), icon: "equalizer", italic: true },
    GenreTone { base: hex_rgb(0x4C6224), highlight: hex_rgb(0x60762F), icon: "library_music", italic: false },
    GenreTone { base: hex_rgb(0x76404A), highlight: hex_rgb(0xA9616D), icon: "radio", italic: true },
    GenreTone { base: hex_rgb(0x36517A), highlight: hex_rgb(0x496F9C), icon: "music_note", italic: false },
    GenreTone { base: hex_rgb(0x604784), highlight: hex_rgb(0x795F9E), icon: "queue_music", italic: true },
];

/// Deterministic tone lookup mirroring `src/genrePalette.js`.
pub fn genre_tone_for(name: &str) -> GenreTone {
    let n = name.trim().to_ascii_lowercase();
    if n.contains("jazz") {
        return GENRE_TONES[0];
    }
    if n.contains("afro") {
        return GENRE_TONES[1];
    }
    if n.contains("indie") || n.contains("alternative") {
        return GENRE_TONES[2];
    }
    if n.contains("r&b") || n.contains("soul") {
        return GENRE_TONES[3];
    }
    if n.contains("hip") || n.contains("rap") {
        return GENRE_TONES[7];
    }
    if n.contains("rock") {
        return GENRE_TONES[4];
    }
    if n.contains("electronic") || n.contains("dance") {
        return GENRE_TONES[5];
    }
    if n.contains("pop") {
        return GENRE_TONES[9];
    }
    if n.contains("classical") {
        return GENRE_TONES[10];
    }
    if n.contains("soundtrack") {
        return GENRE_TONES[11];
    }
    let mut hash: u32 = 0;
    for ch in n.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(ch as u32) & 0x7FFF_FFFF;
    }
    GENRE_TONES[(hash as usize) % GENRE_TONES.len()]
}

#[derive(Deserialize)]
struct RawTaxonomy {
    #[serde(default)]
    groups: Vec<(String, Vec<String>)>,
    #[serde(default)]
    hints: Vec<(String, Vec<String>)>,
    #[serde(default)]
    noise: Vec<String>,
}

struct Taxonomy {
    aliases: HashMap<String, String>,
    known_keys: HashSet<String>,
    normalized_hints: Vec<(String, Vec<String>)>,
    noise: HashSet<String>,
}

/// Lightweight Latin diacritic fold matching NFKD + combining-mark strip
/// for all common European/music-tag characters without pulling `unicode-normalization`.
fn fold_latin_char(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' | 'Ă' | 'Ą' => 'a',
        'ç' | 'ć' | 'č' | 'Ç' | 'Ć' | 'Č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'Ì' | 'Í' | 'Î' | 'Ï' | 'Ī' | 'Į' => 'i',
        'ñ' | 'ń' | 'ň' | 'Ñ' | 'Ń' | 'Ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Ō' | 'Ő' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' | 'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ū' | 'Ů' | 'Ű' | 'Ų' => 'u',
        'ý' | 'ÿ' | 'Ý' | 'Ÿ' => 'y',
        'ž' | 'ź' | 'ż' | 'Ž' | 'Ź' | 'Ż' => 'z',
        'š' | 'ś' | 'ş' | 'Š' | 'Ś' | 'Ş' => 's',
        'ř' | 'Ř' => 'r',
        'ď' | 'Ď' => 'd',
        'ť' | 'Ť' => 't',
        'ł' | 'Ł' => 'l',
        _ => c,
    }
}

/// Same Unicode/case/punctuation identity as `taxonomyKey` in `electron/genreList.js`.
pub fn taxonomy_key(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        let folded = fold_latin_char(c);
        for lc in folded.to_lowercase() {
            if lc.is_alphanumeric() {
                out.push(lc);
            }
        }
    }
    out
}

/// Diacritic-folded lowercase space-separated words matching `genreWords` in `electron/genreList.js`.
pub fn genre_words(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut prev_space = true;
    for c in value.chars() {
        let folded = fold_latin_char(c);
        let mut is_alnum = false;
        for lc in folded.to_lowercase() {
            if lc.is_alphanumeric() {
                out.push(lc);
                prev_space = false;
                is_alnum = true;
            }
        }
        if !is_alnum && !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim_end().to_string()
}

static TAXONOMY: OnceLock<Taxonomy> = OnceLock::new();

fn taxonomy() -> &'static Taxonomy {
    TAXONOMY.get_or_init(|| {
        let raw: RawTaxonomy = serde_json::from_str(GENRE_TAXONOMY_JSON).unwrap_or(RawTaxonomy {
            groups: Vec::new(),
            hints: Vec::new(),
            noise: Vec::new(),
        });
        let mut aliases = HashMap::new();
        let mut known_keys = HashSet::new();
        for (canonical, list) in raw.groups {
            let ck = taxonomy_key(&canonical);
            known_keys.insert(ck.clone());
            aliases.insert(ck, canonical.clone());
            for alias in list {
                let ak = taxonomy_key(&alias);
                if !ak.is_empty() {
                    aliases.insert(ak, canonical.clone());
                }
            }
        }
        let normalized_hints = raw
            .hints
            .into_iter()
            .map(|(family, hints)| {
                let hs = hints
                    .into_iter()
                    .map(|h| genre_words(&h))
                    .filter(|h| !h.is_empty())
                    .collect();
                (family, hs)
            })
            .collect();
        let noise = raw
            .noise
            .into_iter()
            .map(|s| taxonomy_key(&s))
            .filter(|s| !s.is_empty())
            .collect();
        Taxonomy {
            aliases,
            known_keys,
            normalized_hints,
            noise,
        }
    })
}

fn inferred_genre_family(raw: &str) -> Option<&'static str> {
    let words = genre_words(raw);
    if words.is_empty() {
        return None;
    }
    let padded = format!(" {words} ");
    let mut result: Option<&'static str> = None;
    for (family, hints) in &taxonomy().normalized_hints {
        let matched = hints.iter().any(|hint| padded.contains(&format!(" {hint} ")));
        if !matched {
            continue;
        }
        // "indie" and "alternative" are fallback modifiers unless no stronger style matched.
        if family == "Indie / Alternative" && result.is_some() {
            continue;
        }
        if result == Some("Indie / Alternative") {
            result = Some(family.as_str());
            continue;
        }
        if let Some(prev) = result {
            if prev != family.as_str() {
                return None;
            }
        }
        result = Some(family.as_str());
    }
    result
}

pub fn is_noise_genre(name: &str) -> bool {
    let key = taxonomy_key(name);
    key.is_empty() || key.chars().all(|c| c.is_ascii_digit()) || taxonomy().noise.contains(&key)
}

/// Convert a raw genre tag into a canonical display category (matching `electron/genreList.js`).
pub fn normalize_genre_name(value: &str) -> Option<String> {
    let key = taxonomy_key(value);
    if key.is_empty() || key.chars().all(|c| c.is_ascii_digit()) || taxonomy().noise.contains(&key)
    {
        return None;
    }
    if let Some(canonical) = taxonomy().aliases.get(&key) {
        return Some(canonical.clone());
    }
    if let Some(family) = inferred_genre_family(value) {
        return Some(family.to_string());
    }
    Some(OTHER_GENRE.to_string())
}

pub fn parent_genre(name: &str) -> String {
    normalize_genre_name(name).unwrap_or_else(|| name.trim().to_string())
}

/// Split `"Rock / Pop; Indie"` on `/`, `\`, `;`, `,`, `|` without duplicates.
pub fn split_genres(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for part in value.split(['\\', '/', ';', ',', '|']) {
        let name = part.split_whitespace().collect::<Vec<_>>().join(" ");
        let key = taxonomy_key(&name);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        out.push(name);
    }
    out
}

/// Every raw tag of a track mapped into broad, deduplicated canonical categories.
pub fn track_genres(genre: Option<&str>, genres: &[String]) -> Vec<String> {
    let mut joined = Vec::new();
    if let Some(g) = genre {
        if !g.trim().is_empty() {
            joined.push(g.to_string());
        }
    }
    for g in genres {
        if !g.trim().is_empty() {
            joined.push(g.clone());
        }
    }
    let raw_parts = split_genres(&joined.join(","));
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in raw_parts {
        let Some(name) = normalize_genre_name(&raw) else {
            continue;
        };
        let key = taxonomy_key(&name);
        if seen.insert(key) {
            out.push(name);
        }
    }
    out
}

pub fn is_known_canonical_key(key: &str) -> bool {
    taxonomy().known_keys.contains(key)
}

pub fn visible_genres(genres: &[String], rare_keys: &HashSet<String>) -> Vec<String> {
    let common: Vec<String> = genres
        .iter()
        .filter(|name| name.as_str() != OTHER_GENRE && !rare_keys.contains(&taxonomy_key(name)))
        .cloned()
        .collect();
    if !common.is_empty() {
        return common;
    }
    if !genres.is_empty() && !rare_keys.contains(OTHER_KEY) {
        return vec![OTHER_GENRE.to_string()];
    }
    Vec::new()
}

/// Build Electron-exact genre buckets: returns `(canonical_buckets, no_genre_track_indices)`.
/// Recognized genres always appear (even with 1 track). Unrecognized/ambiguous tags collapse
/// into `"Other"`, and if `"Other"` has fewer than `MIN_GENRE_TRACKS` it folds into `"No genre"`.
pub fn build_genre_buckets(
    tracks: &[(Option<&str>, &[String])],
) -> (Vec<(String, Vec<usize>)>, Vec<usize>) {
    let per_track: Vec<Vec<String>> = tracks
        .iter()
        .map(|(g, gs)| track_genres(*g, gs))
        .collect();

    let mut counts: HashMap<String, usize> = HashMap::new();
    for gs in &per_track {
        for name in gs {
            *counts.entry(taxonomy_key(name)).or_insert(0) += 1;
        }
    }

    let mut rare_keys: HashSet<String> = counts
        .iter()
        .filter(|(key, count)| {
            key.as_str() != OTHER_KEY
                && !is_known_canonical_key(key)
                && **count < MIN_GENRE_TRACKS
        })
        .map(|(k, _)| k.clone())
        .collect();

    let other_count = per_track
        .iter()
        .filter(|gs| visible_genres(gs, &rare_keys).iter().any(|n| n == OTHER_GENRE))
        .count();
    if other_count < MIN_GENRE_TRACKS {
        rare_keys.insert(OTHER_KEY.to_string());
    }

    let mut by_key: HashMap<String, (String, Vec<usize>)> = HashMap::new();
    let mut none_indices = Vec::new();
    for (idx, gs) in per_track.iter().enumerate() {
        let vis = visible_genres(gs, &rare_keys);
        if vis.is_empty() {
            none_indices.push(idx);
            continue;
        }
        for name in vis {
            let key = taxonomy_key(&name);
            by_key
                .entry(key)
                .or_insert_with(|| (name, Vec::new()))
                .1
                .push(idx);
        }
    }

    let mut out: Vec<(String, Vec<usize>)> = by_key.into_values().collect();
    out.sort_by(|a, b| {
        b.1.len()
            .cmp(&a.1.len())
            .then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))
    });
    (out, none_indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taxonomy_groups_subgenres_and_palette_is_deterministic() {
        assert_eq!(
            normalize_genre_name("video game soundtrack").as_deref(),
            Some("Soundtrack")
        );
        assert_eq!(
            normalize_genre_name("deep melodic techno").as_deref(),
            Some("Electronic")
        );
        assert_eq!(normalize_genre_name("Music"), None);
        assert_eq!(normalize_genre_name("1234"), None);
        assert_eq!(taxonomy_key("Électroniqué / Pop"), "electroniquepop");

        let split = split_genres("Rock / Pop; Indie, Rock");
        assert_eq!(split, vec!["Rock", "Pop", "Indie"]);

        // Single-track ambiguous/unrecognized tag folds into No genre (Other < 2)
        let (buckets, none) = build_genre_buckets(&[
            (Some("Deep Melodic Techno"), &[]),
            (Some("SuperObscureMadeUpTag"), &[]),
        ]);
        assert!(buckets.iter().any(|(n, idxs)| n == "Electronic" && idxs == &vec![0]));
        assert_eq!(none, vec![1]);

        let a = genre_tone_for("Hip-Hop");
        let b = genre_tone_for("hip-hop");
        assert_eq!(a.base.r, b.base.r);
        assert_eq!(a.icon, "equalizer");
        assert!(a.italic);
    }
}
