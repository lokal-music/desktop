use crate::model::RepeatMode;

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
    rng_state: u64,
}

impl PlayQueue {
    pub fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self {
            order: Vec::new(),
            active: Vec::new(),
            cursor: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            rng_state: seed ^ 0xA076_1D64_78BD_642F,
        }
    }

    pub fn set_queue(&mut self, indices: Vec<usize>, start_pos: usize) -> Option<usize> {
        if indices.is_empty() {
            self.clear();
            return None;
        }
        let start_pos = start_pos.min(indices.len() - 1);
        let chosen = indices[start_pos];
        self.order = indices;
        if self.shuffle {
            self.rebuild_shuffled(Some(chosen));
        } else {
            self.active = self.order.clone();
            self.cursor = Some(start_pos);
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

    pub fn jump_to_upcoming(&mut self, upcoming_offset: usize) -> Option<usize> {
        let c = self.cursor?;
        let target = c + 1 + upcoming_offset;
        if target < self.active.len() {
            self.cursor = Some(target);
            return self.current_track_index();
        }
        None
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

    pub fn remove_upcoming(&mut self, upcoming_offset: usize) {
        if let Some(c) = self.cursor {
            let idx = c + 1 + upcoming_offset;
            if idx < self.active.len() {
                self.active.remove(idx);
            }
        }
    }

    pub fn clear(&mut self) {
        self.order.clear();
        self.active.clear();
        self.cursor = None;
    }

    pub fn next(&mut self, manual: bool) -> Option<usize> {
        if self.active.is_empty() {
            return None;
        }
        let cur = self.cursor.unwrap_or(0);
        if !manual && self.repeat == RepeatMode::One {
            return self.active.get(cur).copied();
        }
        if cur + 1 < self.active.len() {
            self.cursor = Some(cur + 1);
            self.active.get(cur + 1).copied()
        } else if self.repeat == RepeatMode::All || (manual && self.repeat == RepeatMode::One) {
            self.cursor = Some(0);
            self.active.first().copied()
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
        let current = self.current_track_index();
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.rebuild_shuffled(current);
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

    fn rebuild_shuffled(&mut self, pin_first: Option<usize>) {
        let mut items = self.order.clone();
        // Fisher-Yates using fast xorshift64*
        for i in (1..items.len()).rev() {
            let j = (self.next_rand() as usize) % (i + 1);
            items.swap(i, j);
        }
        if let Some(first) = pin_first {
            if let Some(pos) = items.iter().position(|&x| x == first) {
                items.swap(0, pos);
            }
            self.cursor = if items.is_empty() { None } else { Some(0) };
        }
        self.active = items;
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

impl Default for PlayQueue {
    fn default() -> Self {
        Self::new()
    }
}
