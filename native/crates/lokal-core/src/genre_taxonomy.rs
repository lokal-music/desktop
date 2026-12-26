//! Genre taxonomy grouping (from `electron/genreTaxonomy.json`) and semantic
//! chromatic palette (1:1 port of `src/genrePalette.js`).

use crate::model::RgbColor;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const GENRE_TAXONOMY_JSON: &str = include_str!("../../../../electron/genreTaxonomy.json");

#[derive(Debug, Clone, Copy)]
pub struct GenreTone {
    pub base: RgbColor,
    pub highlight: RgbColor,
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
    GenreTone { base: hex_rgb(0x503787), highlight: hex_rgb(0x8260D1), italic: false },
    GenreTone { base: hex_rgb(0x866011), highlight: hex_rgb(0x966B18), italic: false },
    GenreTone { base: hex_rgb(0x23503D), highlight: hex_rgb(0x307755), italic: true },
    GenreTone { base: hex_rgb(0x075B79), highlight: hex_rgb(0x116C8F), italic: false },
    GenreTone { base: hex_rgb(0x713B55), highlight: hex_rgb(0xA45D7F), italic: true },
    GenreTone { base: hex_rgb(0x514F80), highlight: hex_rgb(0x5E68A0), italic: false },
    GenreTone { base: hex_rgb(0x854D28), highlight: hex_rgb(0x985C35), italic: false },
    GenreTone { base: hex_rgb(0x22586B), highlight: hex_rgb(0x28748A), italic: true },
    GenreTone { base: hex_rgb(0x4C6224), highlight: hex_rgb(0x60762F), italic: false },
    GenreTone { base: hex_rgb(0x76404A), highlight: hex_rgb(0xA9616D), italic: true },
    GenreTone { base: hex_rgb(0x36517A), highlight: hex_rgb(0x496F9C), italic: false },
    GenreTone { base: hex_rgb(0x604784), highlight: hex_rgb(0x795F9E), italic: true },
];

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
    noise: Vec<String>,
}

struct Taxonomy {
    alias_to_parent: HashMap<String, String>,
    noise: HashSet<String>,
}

static TAXONOMY: OnceLock<Taxonomy> = OnceLock::new();

fn taxonomy() -> &'static Taxonomy {
    TAXONOMY.get_or_init(|| {
        let raw: RawTaxonomy = serde_json::from_str(GENRE_TAXONOMY_JSON).unwrap_or(RawTaxonomy {
            groups: Vec::new(),
            noise: Vec::new(),
        });
        let mut alias_to_parent = HashMap::new();
        for (parent, children) in raw.groups {
            alias_to_parent.insert(parent.to_ascii_lowercase(), parent.clone());
            for child in children {
                alias_to_parent.insert(child.trim().to_ascii_lowercase(), parent.clone());
            }
        }
        let noise = raw
            .noise
            .into_iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .collect();
        Taxonomy {
            alias_to_parent,
            noise,
        }
    })
}

pub fn is_noise_genre(name: &str) -> bool {
    let key = name.trim().to_ascii_lowercase();
    key.is_empty() || key == "music" || taxonomy().noise.contains(&key)
}

pub fn parent_genre(name: &str) -> String {
    let key = name.trim().to_ascii_lowercase();
    if let Some(parent) = taxonomy().alias_to_parent.get(&key) {
        return parent.clone();
    }
    for (alias, parent) in &taxonomy().alias_to_parent {
        if alias.len() >= 4 && key.contains(alias.as_str()) {
            return parent.clone();
        }
    }
    name.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taxonomy_groups_subgenres_and_palette_is_deterministic() {
        assert_eq!(parent_genre("video game soundtrack"), "Soundtrack");
        assert!(is_noise_genre("Music"));
        let a = genre_tone_for("Hip-Hop");
        let b = genre_tone_for("hip-hop");
        assert_eq!(a.base.r, b.base.r);
        assert_eq!(a.base.g, b.base.g);
    }
}
