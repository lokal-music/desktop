//! Flow endless mood mix engine — 1:1 port of `src/flow/engine.js`.

use crate::model::Track;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowMood {
    Flow,
    Love,
    Workout,
    Chill,
    Party,
    Focus,
    Melancholy,
}

impl FlowMood {
    pub const ALL: [Self; 7] = [
        Self::Flow,
        Self::Love,
        Self::Workout,
        Self::Chill,
        Self::Party,
        Self::Focus,
        Self::Melancholy,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Flow => "Flow",
            Self::Love => "Love",
            Self::Workout => "Workout",
            Self::Chill => "Chill",
            Self::Party => "Party",
            Self::Focus => "Focus",
            Self::Melancholy => "Melancholy",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Flow => "Everything you love, and more",
            Self::Love => "Warm, tender, close",
            Self::Workout => "High energy, steady beat",
            Self::Chill => "Slow down, breathe",
            Self::Party => "Danceable and bright",
            Self::Focus => "Instrumental, unobtrusive",
            Self::Melancholy => "For the grey days",
        }
    }

    fn genre_keywords(self) -> &'static [&'static str] {
        match self {
            Self::Flow => &[],
            Self::Love => &[
                "r&b", "rnb", "soul", "neo soul", "love", "romance", "ballad", "bossa nova",
                "quiet storm", "slow jam",
            ],
            Self::Workout => &[
                "edm", "electronic", "hip hop", "hip-hop", "rap", "trap", "drum and bass", "dnb",
                "dubstep", "rock", "metal", "punk", "hardstyle", "phonk", "workout",
            ],
            Self::Chill => &[
                "chill", "lo-fi", "lofi", "ambient", "downtempo", "chillhop", "acoustic", "jazz",
                "bossa nova", "indie folk", "dream pop", "trip hop", "neo soul",
            ],
            Self::Party => &[
                "dance", "house", "disco", "edm", "reggaeton", "dancehall", "funk", "afrobeats",
                "pop", "electropop", "k-pop", "latin", "party",
            ],
            Self::Focus => &[
                "classical", "ambient", "lo-fi", "lofi", "post-rock", "soundtrack", "score",
                "piano", "instrumental", "jazz", "minimal", "study", "modern classical",
            ],
            Self::Melancholy => &[
                "sad", "emo", "slowcore", "singer-songwriter", "blues", "darkwave", "shoegaze",
                "sadcore", "indie folk", "ballad",
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowTuner {
    pub adventurous: f32,
    pub recent: f32,
    pub genres: BTreeMap<String, bool>,
    pub source: Option<String>,
}

impl Default for FlowTuner {
    fn default() -> Self {
        Self {
            adventurous: 0.3,
            recent: 0.4,
            genres: BTreeMap::new(),
            source: None,
        }
    }
}

pub fn track_genres(track: &Track) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    if let Some(raw) = &track.genre {
        for part in raw.split([',', ';', '/']) {
            let g = part.trim().to_ascii_lowercase();
            if !g.is_empty() && seen.insert(g.clone()) {
                out.push(g);
            }
        }
    }
    out
}

fn genre_matches(genres: &[String], words: &[&str]) -> bool {
    genres
        .iter()
        .any(|g| words.iter().any(|w| g == w || g.contains(w)))
}

pub fn mood_score(track: &Track, mood: FlowMood) -> f32 {
    if mood == FlowMood::Flow {
        return 1.0;
    }
    let genres = track_genres(track);
    if genres.is_empty() {
        return 0.4;
    }
    if genre_matches(&genres, mood.genre_keywords()) {
        0.75
    } else {
        0.25
    }
}

pub fn genre_weight(track: &Track, genres: &BTreeMap<String, bool>) -> f32 {
    if genres.is_empty() {
        return 1.0;
    }
    let own = track_genres(track);
    if own.is_empty() {
        return 1.0;
    }
    let added: Vec<&str> = genres
        .iter()
        .filter(|(_, on)| **on)
        .map(|(k, _)| k.as_str())
        .collect();
    let off: Vec<&str> = genres
        .iter()
        .filter(|(_, on)| !**on)
        .map(|(k, _)| k.as_str())
        .collect();
    if !added.is_empty() && genre_matches(&own, &added) {
        return 1.8;
    }
    if !off.is_empty() && own.iter().all(|g| genre_matches(&[g.clone()], &off)) {
        return 0.0;
    }
    1.0
}

pub fn top_flow_genres(tracks: &[Track], limit: usize) -> Vec<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for t in tracks {
        let w = if t.liked || t.play_count > 0 { 2 } else { 1 };
        for g in track_genres(t) {
            *counts.entry(g).or_default() += w;
        }
    }
    let mut items: Vec<(String, usize)> = counts.into_iter().collect();
    items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    items.into_iter().take(limit).map(|(g, _)| g).collect()
}

fn primary_artist_key(artist: &str) -> String {
    let lower = artist.to_ascii_lowercase();
    for sep in [",", "&", " feat. ", " feat ", " ft. ", " ft "] {
        if let Some(pos) = lower.find(sep) {
            return lower[..pos].trim().to_string();
        }
    }
    lower.trim().to_string()
}

fn song_key(t: &Track) -> String {
    format!(
        "{}\0{}",
        t.artist.trim().to_ascii_lowercase(),
        t.title.trim().to_ascii_lowercase()
    )
}

/// Deterministic fast PRNG (xorshift64*) so Flow doesn't need an extra `rand` crate.
struct XorShift64(u64);
impl XorShift64 {
    fn next_f64(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        let v = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (v >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

pub fn pick_flow_indices(
    tracks: &[Track],
    mood: FlowMood,
    tuner: &FlowTuner,
    count: usize,
    exclude_ids: &HashSet<String>,
    seed: u64,
) -> Vec<usize> {
    if tracks.is_empty() || count == 0 {
        return Vec::new();
    }
    let mut rng = XorShift64(seed.max(0x9e37_79b9_7f4a_7c15));
    let max_plays = tracks.iter().map(|t| t.play_count).max().unwrap_or(1).max(1) as f32;
    let mut seen_keys = HashSet::new();
    let mut fresh_pool: Vec<(usize, f32)> = Vec::new();
    let mut fav_pool: Vec<(usize, f32)> = Vec::new();

    for (idx, t) in tracks.iter().enumerate() {
        if exclude_ids.contains(&t.id) {
            continue;
        }
        if !seen_keys.insert(song_key(t)) {
            continue;
        }
        let fit = mood_score(t, mood);
        let gw = genre_weight(t, &tuner.genres);
        if gw <= 0.0 || (mood != FlowMood::Flow && fit < 0.55) {
            continue;
        }
        let fresh = !t.liked && t.play_count == 0;
        let base = if fresh {
            1.0
        } else {
            let liked = if t.liked { 1.0 } else { 0.0 };
            let play_norm = (t.play_count as f32 + 1.0).ln() / (max_plays + 1.0).ln();
            let all_time = 0.5 * liked + 0.5 * play_norm;
            let recency = if t.added_at > 0 { 0.5 } else { 0.3 };
            0.15 + ((1.0 - tuner.recent.clamp(0.0, 1.0)) * all_time
                + tuner.recent.clamp(0.0, 1.0) * (0.5 * all_time + 0.5 * recency))
        };
        let weight = base * gw * if mood == FlowMood::Flow { 1.0 } else { fit * fit };
        if fresh {
            fresh_pool.push((idx, weight));
        } else {
            fav_pool.push((idx, weight));
        }
    }

    let weighted_pick = |pool: &[(usize, f32)],
                         recent_artists: &[String],
                         allow_repeat: bool,
                         rng: &mut XorShift64|
     -> Option<usize> {
        let mut total = 0.0f64;
        for &(idx, w) in pool {
            if allow_repeat || !recent_artists.contains(&primary_artist_key(&tracks[idx].artist)) {
                total += w.max(0.0) as f64;
            }
        }
        if total <= 0.0 {
            return None;
        }
        let mut at = rng.next_f64() * total;
        for (pos, &(idx, w)) in pool.iter().enumerate() {
            if !allow_repeat && recent_artists.contains(&primary_artist_key(&tracks[idx].artist)) {
                continue;
            }
            let ww = w.max(0.0) as f64;
            at -= ww;
            if at <= 0.0 && ww > 0.0 {
                return Some(pos);
            }
        }
        pool.iter().enumerate().rev().find_map(|(pos, &(idx, w))| {
            (w > 0.0
                && (allow_repeat
                    || !recent_artists.contains(&primary_artist_key(&tracks[idx].artist))))
            .then_some(pos)
        })
    };

    let fresh_share = 0.1 + 0.6 * tuner.adventurous.clamp(0.0, 1.0);
    let mut fresh_credit = 0.5f32;
    let mut out = Vec::with_capacity(count);
    let mut recent_artists: Vec<String> = Vec::new();

    while out.len() < count && (!fresh_pool.is_empty() || !fav_pool.is_empty()) {
        fresh_credit += fresh_share;
        let want_fresh = fresh_credit >= 1.0 && !fresh_pool.is_empty();
        let use_fresh = want_fresh || fav_pool.is_empty();
        if use_fresh {
            fresh_credit -= 1.0;
        }
        let picked_idx = if use_fresh {
            if let Some(p) = weighted_pick(&fresh_pool, &recent_artists, false, &mut rng) {
                fresh_pool.remove(p).0
            } else if let Some(p) = weighted_pick(&fav_pool, &recent_artists, false, &mut rng) {
                fav_pool.remove(p).0
            } else if let Some(p) = weighted_pick(&fresh_pool, &recent_artists, true, &mut rng) {
                fresh_pool.remove(p).0
            } else {
                break;
            }
        } else if let Some(p) = weighted_pick(&fav_pool, &recent_artists, false, &mut rng) {
            fav_pool.remove(p).0
        } else if let Some(p) = weighted_pick(&fresh_pool, &recent_artists, false, &mut rng) {
            fresh_pool.remove(p).0
        } else if let Some(p) = weighted_pick(&fav_pool, &recent_artists, true, &mut rng) {
            fav_pool.remove(p).0
        } else {
            break;
        };
        recent_artists.push(primary_artist_key(&tracks[picked_idx].artist));
        if recent_artists.len() > 3 {
            recent_artists.remove(0);
        }
        out.push(picked_idx);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::QualityTier;

    fn mk(id: &str, artist: &str, genre: &str, liked: bool, plays: u32) -> Track {
        Track {
            id: id.into(),
            file_path: format!("/m/{id}.flac"),
            title: format!("Track {id}"),
            artist: artist.into(),
            album: "A".into(),
            album_artist: None,
            track_num: None,
            disc_num: None,
            year: None,
            genre: Some(genre.into()),
            genres: vec![genre.into()],
            duration_secs: 200.0,
            artwork_path: None,
            bitrate_kbps: None,
            sample_rate: Some(44100),
            bit_depth: Some(16),
            codec: Some("FLAC".into()),
            lossless: true,
            atmos_verified: false,
            spectral_verdict: None,
            play_count: plays,
            liked,
            added_at: 100,
            quality_tier: QualityTier::Lossless,
        }
    }

    #[test]
    fn flow_filters_mood_and_respects_genre_exclusions() {
        let tracks = vec![
            mk("1", "Artist A", "Ambient, Lo-Fi", true, 5),
            mk("2", "Artist B", "Jazz, Chill", false, 0),
            mk("3", "Artist C", "Death Metal", true, 20),
            mk("4", "Artist D", "Jazz", false, 0),
        ];
        let mut tuner = FlowTuner::default();
        let chill = pick_flow_indices(&tracks, FlowMood::Chill, &tuner, 10, &HashSet::new(), 42);
        assert_eq!(chill.len(), 3);
        assert!(!chill.contains(&2));

        // Electron rule: excluding "jazz" drops single-genre "Jazz", keeps "Jazz, Chill"
        // until both "jazz" and "chill" are excluded.
        tuner.genres.insert("jazz".into(), false);
        let chill_no_jazz = pick_flow_indices(&tracks, FlowMood::Chill, &tuner, 10, &HashSet::new(), 42);
        assert!(!chill_no_jazz.contains(&3));
        assert!(chill_no_jazz.contains(&0));
        assert!(chill_no_jazz.contains(&1));

        tuner.genres.insert("chill".into(), false);
        let chill_no_both = pick_flow_indices(&tracks, FlowMood::Chill, &tuner, 10, &HashSet::new(), 42);
        assert_eq!(chill_no_both, vec![0]);
    }
}
