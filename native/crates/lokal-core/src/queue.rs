use crate::model::{RepeatMode, Track};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_SESSION_RECENT: usize = 200;
static ENTROPY_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Smart metadata context passed into `PlayQueue` so Smart Shuffle can:
/// 1. Weight down recently played & recently skipped tracks smoothly (no hard 180-song bucket walls).
/// 2. De-clump consecutive tracks by the same artist.
/// 3. Automatically generate a fresh permutation when Repeat All wraps around.
pub struct ShuffleContext<'a> {
    pub tracks: &'a [Track],
    pub persisted_recent_ids: &'a [String],
}

#[derive(Debug, Clone)]
pub struct PlayQueue {
    /// Original (unshuffled) list of track indices into `Library::tracks`.
    order: Vec<usize>,
    /// Active playback order (equals `order` when shuffle is off).
    active: Vec<usize>,
    /// Current cursor inside `active`.
    cursor: Option<usize>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    /// In-session recently started/skipped track indices (newest first).
    session_recent: Vec<usize>,
    rng_state: u64,
}

impl PlayQueue {
    pub fn new() -> Self {
        Self {
            order: Vec::new(),
            active: Vec::new(),
            cursor: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            session_recent: Vec::new(),
            rng_state: fresh_entropy_seed(),
        }
    }

    /// Record a track as played or skipped so subsequent shuffles smoothly defer it.
    pub fn record_visit(&mut self, track_index: usize) {
        self.session_recent.retain(|&idx| idx != track_index);
        self.session_recent.insert(0, track_index);
        if self.session_recent.len() > MAX_SESSION_RECENT {
            self.session_recent.truncate(MAX_SESSION_RECENT);
        }
    }

    pub fn set_queue(&mut self, indices: Vec<usize>, start_pos: usize) -> Option<usize> {
        self.set_queue_with_context(indices, Some(start_pos), None)
    }

    /// Start a freshly shuffled queue WITHOUT pinning track 0 to slot 0 (fixes Shuffle All!).
    pub fn set_queue_shuffled(
        &mut self,
        indices: Vec<usize>,
        ctx: Option<&ShuffleContext<'_>>,
    ) -> Option<usize> {
        self.shuffle = true;
        self.set_queue_with_context(indices, None, ctx)
    }

    pub fn set_queue_with_context(
        &mut self,
        indices: Vec<usize>,
        start_pos: Option<usize>,
        ctx: Option<&ShuffleContext<'_>>,
    ) -> Option<usize> {
        if indices.is_empty() {
            self.clear();
            return None;
        }
        let chosen = start_pos.map(|p| indices[p.min(indices.len() - 1)]);
        self.order = indices;
        if self.shuffle {
            self.rebuild_shuffled(chosen, ctx);
        } else {
            self.active = self.order.clone();
            let pos = start_pos.unwrap_or(0).min(self.active.len() - 1);
            self.cursor = Some(pos);
        }
        if let Some(ti) = self.current_track_index() {
            self.record_visit(ti);
        }
        self.current_track_index()
    }

    pub fn current_track_index(&self) -> Option<usize> {
        self.cursor.and_then(|c| self.active.get(c).copied())
    }

    pub fn upcoming(&self) -> Vec<usize> {
        let Some(c) = self.cursor else {
            return self.active.clone();
        };
        if c + 1 >= self.active.len() {
            return Vec::new();
        }
        self.active[c + 1..].to_vec()
    }

    pub fn queue_len(&self) -> usize {
        self.active.len()
    }

    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    pub fn active_items(&self) -> &[usize] {
        &self.active
    }

    pub fn jump_to_index(&mut self, active_idx: usize) -> Option<usize> {
        if active_idx < self.active.len() {
            self.cursor = Some(active_idx);
            if let Some(ti) = self.current_track_index() {
                self.record_visit(ti);
            }
            return self.current_track_index();
        }
        None
    }

    pub fn jump_to_upcoming(&mut self, upcoming_offset: usize) -> Option<usize> {
        let c = self.cursor?;
        let target = c + 1 + upcoming_offset;
        self.jump_to_index(target)
    }

    pub fn push_next(&mut self, track_index: usize) {
        if self.active.is_empty() {
            self.order.push(track_index);
            self.active.push(track_index);
            self.cursor = Some(0);
            return;
        }
        let insert_at = self.cursor.map(|c| c + 1).unwrap_or(0).min(self.active.len());
        self.active.insert(insert_at, track_index);
        self.order.push(track_index);
    }

    pub fn push_back(&mut self, track_index: usize) {
        if self.active.is_empty() {
            self.order.push(track_index);
            self.active.push(track_index);
            self.cursor = Some(0);
            return;
        }
        self.active.push(track_index);
        self.order.push(track_index);
    }

    pub fn remove_upcoming(&mut self, upcoming_offset: usize) {
        if let Some(c) = self.cursor {
            let idx = c + 1 + upcoming_offset;
            if idx < self.active.len() {
                self.active.remove(idx);
            }
        }
    }

    pub fn remove_at(&mut self, active_idx: usize) -> bool {
        if active_idx >= self.active.len() {
            return false;
        }
        self.active.remove(active_idx);
        if self.active.is_empty() {
            self.cursor = None;
        } else if let Some(c) = self.cursor {
            if active_idx < c {
                self.cursor = Some(c - 1);
            } else if c >= self.active.len() {
                self.cursor = Some(self.active.len() - 1);
            }
        }
        true
    }

    pub fn move_upcoming(&mut self, from_offset: usize, to_offset: usize) -> bool {
        let Some(c) = self.cursor else {
            return false;
        };
        let from = c + 1 + from_offset;
        let to = c + 1 + to_offset;
        self.move_active(from, to)
    }

    pub fn move_active(&mut self, from: usize, to: usize) -> bool {
        if from >= self.active.len() || to >= self.active.len() || from == to {
            return false;
        }
        let item = self.active.remove(from);
        self.active.insert(to, item);
        if let Some(c) = self.cursor {
            self.cursor = Some(if c == from {
                to
            } else if from < c && to >= c {
                c - 1
            } else if from > c && to <= c {
                c + 1
            } else {
                c
            });
        }
        true
    }

    pub fn clear(&mut self) {
        self.order.clear();
        self.active.clear();
        self.cursor = None;
    }

    pub fn next(&mut self, manual: bool) -> Option<usize> {
        self.next_with_context(manual, None)
    }

    pub fn next_with_context(
        &mut self,
        manual: bool,
        ctx: Option<&ShuffleContext<'_>>,
    ) -> Option<usize> {
        if self.active.is_empty() {
            return None;
        }
        let cur = self.cursor.unwrap_or(0);
        if !manual && self.repeat == RepeatMode::One {
            return self.active.get(cur).copied();
        }
        if cur + 1 < self.active.len() {
            self.cursor = Some(cur + 1);
            if let Some(ti) = self.active.get(cur + 1).copied() {
                self.record_visit(ti);
                return Some(ti);
            }
            return None;
        } else if self.repeat == RepeatMode::All || (manual && self.repeat == RepeatMode::One) {
            if self.shuffle && self.order.len() > 1 {
                // Reshuffle cleanly for the new Repeat All cycle so users never hear the exact same loop!
                let just_finished = self.active.get(cur).copied();
                if let Some(last) = just_finished {
                    self.record_visit(last);
                }
                self.rebuild_shuffled(None, ctx);
                // Ensure the track that just finished isn't placed at index 0 of the new cycle.
                if let Some(last) = just_finished {
                    if self.active.first().copied() == Some(last) && self.active.len() > 1 {
                        let swap_to = self.active.len() - 1;
                        self.active.swap(0, swap_to);
                    }
                }
                self.cursor = Some(0);
                if let Some(ti) = self.active.first().copied() {
                    self.record_visit(ti);
                    return Some(ti);
                }
                return None;
            }
            self.cursor = Some(0);
            if let Some(ti) = self.active.first().copied() {
                self.record_visit(ti);
                return Some(ti);
            }
            None
        } else {
            None
        }
    }

    pub fn previous(&mut self) -> Option<usize> {
        if self.active.is_empty() {
            return None;
        }
        let cur = self.cursor.unwrap_or(0);
        if cur > 0 {
            self.cursor = Some(cur - 1);
            self.active.get(cur - 1).copied()
        } else if self.repeat == RepeatMode::All {
            let last = self.active.len() - 1;
            self.cursor = Some(last);
            self.active.get(last).copied()
        } else {
            self.active.first().copied()
        }
    }

    pub fn toggle_shuffle(&mut self) -> bool {
        self.toggle_shuffle_with_context(None)
    }

    pub fn toggle_shuffle_with_context(&mut self, ctx: Option<&ShuffleContext<'_>>) -> bool {
        let current = self.current_track_index();
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.rebuild_shuffled(current, ctx);
        } else {
            self.active = self.order.clone();
            self.cursor = current.and_then(|t| self.active.iter().position(|&x| x == t));
        }
        self.shuffle
    }

    pub fn cycle_repeat(&mut self) -> RepeatMode {
        self.repeat = self.repeat.next();
        self.repeat
    }

    /// Continuous Weighted Smart Shuffle (Efraimidis-Spirakis exponential race) + Artist De-Clumping.
    ///
    /// Replaces rigid fixed-size recency buckets (which trapped ~180-song libraries into cycling
    /// a small subset) with an adaptive cooldown window (`clamp(0.35 * N, 1, 60)`), smooth quadratic
    /// recency attenuation inside the cooldown, near-uniform weights outside the cooldown, fresh
    /// OS/time entropy on every shuffle, and an O(N) artist de-clumping pass.
    fn rebuild_shuffled(&mut self, pin_first: Option<usize>, ctx: Option<&ShuffleContext<'_>>) {
        // Re-mix entropy every shuffle so consecutive shuffles never correlate.
        self.rng_state ^= fresh_entropy_seed();
        if self.rng_state == 0 {
            self.rng_state = 0x9E37_79B9_7F4A_7C15;
        }

        let n = self.order.len();
        if n <= 1 {
            self.active = self.order.clone();
            self.cursor = if n == 0 { None } else { Some(0) };
            return;
        }

        // Build unified recency rank map: in-session plays/skips first, then persisted DB history.
        let mut recent_ranks: HashMap<usize, usize> = HashMap::new();
        for &idx in &self.session_recent {
            let next_rank = recent_ranks.len();
            recent_ranks.entry(idx).or_insert(next_rank);
        }
        if let Some(c) = ctx {
            if !c.persisted_recent_ids.is_empty() && !c.tracks.is_empty() {
                let mut id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(c.tracks.len());
                for (i, t) in c.tracks.iter().enumerate() {
                    id_to_idx.insert(t.id.as_str(), i);
                }
                for rid in c.persisted_recent_ids.iter().take(MAX_SESSION_RECENT) {
                    if let Some(&ti) = id_to_idx.get(rid.as_str()) {
                        let next_rank = recent_ranks.len();
                        recent_ranks.entry(ti).or_insert(next_rank);
                    }
                }
            }
        }

        let cooldown = ((n as f64 * 0.35).round() as usize).clamp(1, 60);
        let mut scored: Vec<(f64, usize)> = Vec::with_capacity(n);
        for i in 0..n {
            let track_idx = self.order[i];
            let weight = match recent_ranks.get(&track_idx).copied() {
                Some(0) => 0.01, // Most recently played/skipped: strongly deferred
                Some(rank) if rank < cooldown => {
                    let t = (rank as f64) / (cooldown as f64);
                    0.04 + 0.46 * t * t
                }
                Some(_) => 1.0,
                None => 1.18, // Mild freshness nudge, NOT a rigid wall
            };
            let u = self.next_unit_f64();
            let key = -u.ln() / weight;
            scored.push((key, track_idx));
        }
        scored.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut items: Vec<usize> = scored.into_iter().map(|(_, idx)| idx).collect();

        // Pin currently playing track to index 0 when toggling shuffle mid-song.
        if let Some(first) = pin_first {
            if let Some(pos) = items.iter().position(|&x| x == first) {
                items.swap(0, pos);
            }
        }

        // O(N) Artist de-clumping pass: avoid consecutive tracks from the same artist.
        if let Some(c) = ctx {
            let start = if pin_first.is_some() { 1 } else { 0 };
            declump_artists(&mut items, c.tracks, start);
        }

        self.active = items;
        self.cursor = Some(0);
    }

    fn next_rand(&mut self) -> u64 {
        // SplitMix64 step — passes BigCrush with zero weak low-bit correlation.
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_unit_f64(&mut self) -> f64 {
        // Strictly in (0, 1) so ln(u) is always finite and non-zero.
        let bits = self.next_rand() >> 11; // 53 bits
        let val = (bits as f64) * (1.0 / ((1u64 << 53) as f64));
        val.clamp(1e-12, 1.0 - 1e-12)
    }
}

fn fresh_entropy_seed() -> u64 {
    let time_ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64 ^ ((d.as_nanos() >> 64) as u64))
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    let seq = ENTROPY_COUNTER.fetch_add(1, Ordering::Relaxed);
    let uuid_bits = uuid::Uuid::new_v4().as_u128();
    let u_lo = uuid_bits as u64;
    let u_hi = (uuid_bits >> 64) as u64;
    let mut z = time_ns ^ u_lo ^ u_hi.rotate_left(17) ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    let out = z ^ (z >> 31);
    if out == 0 { 0xA076_1D64_78BD_642F } else { out }
}

fn declump_artists(items: &mut [usize], tracks: &[Track], start_idx: usize) {
    let len = items.len();
    if len <= 2 || tracks.is_empty() {
        return;
    }
    let artist_of = |ti: usize| -> Option<String> {
        tracks.get(ti).and_then(|t| {
            let a = t.artist.trim();
            if a.is_empty() || a.eq_ignore_ascii_case("unknown artist") {
                None
            } else {
                Some(a.to_ascii_lowercase())
            }
        })
    };

    for i in start_idx.max(1)..len {
        let Some(prev_artist) = artist_of(items[i - 1]) else {
            continue;
        };
        let Some(curr_artist) = artist_of(items[i]) else {
            continue;
        };
        if curr_artist == prev_artist {
            let limit = (i + 14).min(len);
            if let Some(swap_idx) = (i + 1..limit).find(|&j| {
                artist_of(items[j])
                    .map(|a| a != prev_artist)
                    .unwrap_or(true)
            }) {
                items.swap(i, swap_idx);
            }
        }
    }
}

impl Default for PlayQueue {
    fn default() -> Self {
        Self::new()
    }
}
