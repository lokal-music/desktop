//! Apple Music-style lyrics timing math and liquid 3-droplet interlude break physics.
//! 1:1 port of `src/lyrics/timing.js` and `src/lyrics/breakDots.js`.

use crate::model::{LyricLine, LyricWord, LyricsDocument};

pub const RISE_S: f64 = 0.7;
pub const MIN_BREAK_S: f64 = 4.0;
pub const CROSSFADE_MIN_S: f64 = 0.5;
pub const FOCUS_LEAD_S: f64 = 0.3;
pub const HANDOVER_MS: u64 = 420;
pub const BROWSE_IDLE_MS: u64 = 3200;
pub const FALLOFF_ALPHA: [f32; 5] = [1.0, 0.62, 0.50, 0.42, 0.34];
pub const FALLOFF_BLUR: [f32; 5] = [0.0, 0.8, 1.2, 1.8, 2.4];

#[inline]
fn smooth(x: f64) -> f64 {
    let c = x.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

#[inline]
pub fn is_block_script(text: &str) -> bool {
    text.chars().any(|c| {
        ('\u{3040}'..='\u{30ff}').contains(&c)
            || ('\u{3400}'..='\u{9fff}').contains(&c)
            || ('\u{ac00}'..='\u{d7af}').contains(&c)
    })
}

#[inline]
pub fn is_joined_script(text: &str) -> bool {
    text.chars().any(|c| {
        ('\u{0590}'..='\u{08ff}').contains(&c)
            || ('\u{0e00}'..='\u{0e7f}').contains(&c)
            || ('\u{0900}'..='\u{0dff}').contains(&c)
    })
}

#[inline]
pub fn word_end(w: &LyricWord) -> f64 {
    w.end_secs.unwrap_or(w.start_secs + 0.35).max(w.start_secs + 0.001)
}

#[inline]
pub fn unit_progress(w: &LyricWord, t: f64) -> f64 {
    let end = word_end(w);
    if t <= w.start_secs {
        0.0
    } else if t >= end {
        1.0
    } else {
        (t - w.start_secs) / (end - w.start_secs).max(0.001)
    }
}

#[inline]
pub fn unit_lift(w: &LyricWord, t: f64) -> f64 {
    let end = word_end(w);
    let rising = ((t - w.start_secs) / RISE_S).clamp(0.0, 1.0);
    let falling = (1.0 - (t - end) / RISE_S).clamp(0.0, 1.0);
    smooth(rising.min(falling))
}

pub fn line_end_secs(line: &LyricLine, next_time: Option<f64>) -> f64 {
    if let Some(last) = line.words.last() {
        return word_end(last);
    }
    if let Some(nt) = next_time {
        return nt;
    }
    line.time_secs.unwrap_or(0.0) + 4.0
}

pub fn can_grow(w: &LyricWord) -> bool {
    let chars = w.text.chars().count();
    if chars == 0 || chars > 7 || w.text.contains('-') || is_block_script(&w.text) || is_joined_script(&w.text) {
        return false;
    }
    let held = word_end(w) - w.start_secs;
    if chars == 1 {
        held >= 1.1
    } else if chars <= 3 {
        held >= 1.3 + (chars - 2) as f64 * 0.15
    } else if chars == 4 {
        held >= 1.05
    } else {
        held >= 0.9 && held >= chars as f64 * 0.2
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LetterMotion {
    pub lit: f64,
    pub scale: f64,
    pub rise: f64,
    pub shift: f64,
    pub bloom: f64,
}

pub fn sample_grow_letter(w: &LyricWord, letter_idx: usize, letter_count: usize, t: f64) -> LetterMotion {
    let n = letter_count.max(1);
    let end = word_end(w);
    let held = (end - w.start_secs).max(0.001);
    let earned = ((held - 0.4) / 2.6).clamp(0.0, 1.0).powi(2);
    let place = if n > 1 { letter_idx as f64 / (n - 1) as f64 } else { 0.0 };
    let reach = earned * (1.0 - place * 0.45);
    let peak_scale = 1.0 + if n <= 3 { 0.05 } else { 0.04 } + reach * 0.08;
    let peak_rise = 0.03 + reach * 0.06;
    let centre = (letter_idx as f64 + 0.5) / n as f64;
    let p = unit_progress(w, t);
    let lit = (p * n as f64 - letter_idx as f64).clamp(0.0, 1.0);
    let local_t = (t - (w.start_secs + centre * held * 0.55)) / (held * 0.65).max(0.25);
    let env = if local_t <= 0.0 || local_t >= 1.5 {
        0.0
    } else {
        (std::f64::consts::PI * (local_t / 1.5)).sin().powi(2)
    };
    LetterMotion {
        lit,
        scale: 1.0 + (peak_scale - 1.0) * env,
        rise: peak_rise * env,
        shift: (place - 0.5) * 0.025 * env,
        bloom: earned * env,
    }
}

#[derive(Debug, Clone)]
pub struct BreakSpan {
    pub insert_before_idx: usize,
    pub start_secs: f64,
    pub end_secs: f64,
    pub outro: bool,
}

/// Computes instrumental breaks >= 4s (including an outro break when singing ends
/// before track duration minus crossfade).
pub fn find_instrumental_breaks(doc: &LyricsDocument, duration_secs: f64, crossfade_secs: f64) -> Vec<BreakSpan> {
    if !doc.synced || doc.lines.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut last_end = 0.0f64;

    for (idx, line) in doc.lines.iter().enumerate() {
        let Some(start) = line.time_secs else { continue };
        if idx == 0 && start >= MIN_BREAK_S {
            out.push(BreakSpan {
                insert_before_idx: 0,
                start_secs: 0.0,
                end_secs: start,
                outro: false,
            });
        } else if idx > 0 && !line.words.is_empty() && start - last_end >= MIN_BREAK_S {
            out.push(BreakSpan {
                insert_before_idx: idx,
                start_secs: last_end,
                end_secs: start,
                outro: false,
            });
        }
        let next_t = doc.lines.get(idx + 1).and_then(|l| l.time_secs);
        let end = if !line.words.is_empty() {
            line_end_secs(line, next_t)
        } else {
            start
        };
        if end > last_end {
            last_end = end;
        }
    }

    if let Some(last) = doc.lines.last() {
        if !last.words.is_empty() && duration_secs.is_finite() && duration_secs > 0.0 {
            let fade = if crossfade_secs > CROSSFADE_MIN_S { crossfade_secs } else { 0.0 };
            let end = duration_secs - fade;
            if end - last_end >= MIN_BREAK_S {
                out.push(BreakSpan {
                    insert_before_idx: doc.lines.len(),
                    start_secs: last_end,
                    end_secs: end,
                    outro: true,
                });
            }
        }
    }
    out
}

pub fn focus_row_until_vocals_finish(lines: &[LyricLine], t: f64, lead_ahead: f64) -> Option<usize> {
    let mut latest = None;
    for (i, line) in lines.iter().enumerate() {
        let Some(lt) = line.time_secs else { continue };
        if lt <= t + lead_ahead {
            latest = Some(i);
        } else {
            break;
        }
    }
    let latest_idx = latest?;
    for i in 0..latest_idx {
        let line = &lines[i];
        let Some(lt) = line.time_secs else { continue };
        if lt > t || line.words.is_empty() {
            continue;
        }
        if line_end_secs(line, None) > t {
            return Some(i);
        }
    }
    Some(latest_idx)
}

// ============================================================================
// 120Hz Spring-Coupled 3 Liquid Droplet Break Dots (src/lyrics/breakDots.js)
// ============================================================================

pub const DOTS: usize = 3;
pub const DOT_R0: f32 = 10.0;
pub const DOT_S0: f32 = 30.0;
pub const DOT_PAD: f32 = 22.0;
pub const DOTS_WIDTH: f32 = DOT_PAD * 2.0 + (DOTS as f32 - 1.0) * DOT_S0;
pub const DOTS_HEIGHT: f32 = 56.0;
pub const DOTS_CY: f32 = DOTS_HEIGHT / 2.0 + 2.0;

const ENTER_S: f32 = 0.7;
const ANTICIPATE_S: f32 = 0.75;
const OUTRO_S: f32 = 0.3;
const RELEASE_LEAD_S: f32 = 0.06;
const MAX_SCALE: f32 = 1.75;
const Y_MIN: f32 = -13.0;
const Y_MAX: f32 = 9.0;
const STEP_S: f32 = 1.0 / 120.0;
const JUMP_S: f32 = 0.45;

#[derive(Debug, Clone, Copy, Default)]
pub struct Droplet {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub b: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BreakDotsFrame {
    pub visible: bool,
    pub alpha: f32,
    pub glow: f32,
    pub dots: [Droplet; DOTS],
}

#[inline]
fn smooth_f32(x: f32) -> f32 {
    let c = x.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

#[inline]
pub fn wave_period(duration: f32) -> f32 {
    let d = duration.max(0.001);
    d / (d / 2.4).round().max(1.0)
}

#[inline]
pub fn wave_at(u: f32, period: f32, i: usize) -> f32 {
    let sigma = 0.2f32;
    let phase = ((u / period) % 1.0 + 1.0) % 1.0;
    let front = phase * (1.0 + 2.0 * sigma) - sigma;
    let d = (front - (i as f32 + 0.5) / DOTS as f32) / sigma;
    (-d * d).exp()
}

pub struct BreakDotsModel {
    s: [f32; DOTS],
    sv: [f32; DOTS],
    y: [f32; DOTS],
    yv: [f32; DOTS],
    x: [f32; DOTS],
    xv: [f32; DOTS],
    b: [f32; DOTS],
    last_t: Option<f32>,
    popped: bool,
}

impl Default for BreakDotsModel {
    fn default() -> Self {
        Self::new()
    }
}

impl BreakDotsModel {
    pub fn new() -> Self {
        Self {
            s: [0.0; DOTS],
            sv: [0.0; DOTS],
            y: [0.0; DOTS],
            yv: [0.0; DOTS],
            x: [0.0; DOTS],
            xv: [0.0; DOTS],
            b: [0.0; DOTS],
            last_t: None,
            popped: false,
        }
    }

    pub fn step(&mut self, t: f32, dt: f32, start: f32, end: f32, calm: bool) -> BreakDotsFrame {
        let mut frame = BreakDotsFrame::default();
        let rem = end - t;
        let dur = (end - start).max(0.001);
        let outro = OUTRO_S.min(dur * 0.2);
        let anticipate = ANTICIPATE_S.min(dur * 0.25);
        let pop_at = outro * 0.9 + RELEASE_LEAD_S;
        if end <= start || t < start - 0.05 || rem < -0.05 {
            self.last_t = None;
            self.popped = false;
            return frame;
        }

        let u = t - start;
        let enter = smooth_f32(u / ENTER_S);
        let fill_from = ENTER_S * 0.5;
        let fill_to = (fill_from + 0.2).max(dur - outro - anticipate * 0.6);
        let progress = ((u - fill_from) / (fill_to - fill_from)).clamp(0.0, 1.0);
        let energy = 0.4 + 0.6 * smooth_f32(progress);
        let grip = if calm {
            0.0
        } else {
            smooth_f32((outro + RELEASE_LEAD_S + anticipate - rem) / anticipate)
        };
        let release = if calm {
            0.0
        } else {
            (1.0 - (rem - RELEASE_LEAD_S) / outro).clamp(0.0, 1.0)
        };
        let period = wave_period(dur);
        let mid = (DOTS as f32 - 1.0) / 2.0;

        let mut ts = [0.0f32; DOTS];
        let mut ty = [0.0f32; DOTS];
        let mut tx = [0.0f32; DOTS];
        let mut tb = [0.0f32; DOTS];
        for i in 0..DOTS {
            let lit = smooth_f32(progress * DOTS as f32 - i as f32);
            let leaving = if calm {
                0.0
            } else {
                smooth_f32((release * 1.25 - i as f32 * 0.08).clamp(0.0, 1.0))
            };
            let pulse = if calm {
                0.0
            } else {
                wave_at(u, period, i) * energy * (1.0 - grip) * enter
            };
            let spread = (0.15 + 0.85 * enter) * (1.0 - 0.92 * grip) * (1.0 + 0.6 * leaving);
            ts[i] = (0.78 + 0.22 * lit + 0.42 * pulse) * (1.0 + 0.3 * grip) * (1.0 - leaving);
            ty[i] = -9.0 * pulse + 4.0 * grip - 13.0 * leaving;
            tx[i] = (i as f32 - mid) * DOT_S0 * spread;
            let glowing = 0.3 + 0.7 * lit;
            tb[i] = (glowing + (1.0 - glowing) * grip) * (1.0 - leaving);
        }

        let jumped = self
            .last_t
            .map(|lt| (t - lt).abs() > JUMP_S || t < lt - 0.05)
            .unwrap_or(true);
        if jumped {
            self.s = ts;
            self.sv = [0.0; DOTS];
            self.y = ty;
            self.yv = [0.0; DOTS];
            self.x = tx;
            self.xv = [0.0; DOTS];
            self.b = tb;
            self.popped = rem <= pop_at;
        } else {
            if !calm && !self.popped && rem <= pop_at {
                self.popped = true;
                for i in 0..DOTS {
                    self.sv[i] += 5.0 + i as f32 * 1.2;
                    self.yv[i] -= 90.0;
                    self.xv[i] += (i as f32 - mid) * 60.0;
                }
            }
            let clamped_dt = dt.clamp(0.0, 0.05);
            let steps = ((clamped_dt / STEP_S).ceil() as usize).max(1);
            let h = clamped_dt / steps as f32;
            for _ in 0..steps {
                let s = self.s;
                let y = self.y;
                for i in 0..DOTS {
                    let sl = s[i.saturating_sub(1)];
                    let sr = s[(i + 1).min(DOTS - 1)];
                    let yl = y[i.saturating_sub(1)];
                    let yr = y[(i + 1).min(DOTS - 1)];
                    self.sv[i] = (self.sv[i]
                        + (-220.0 * (s[i] - ts[i]) - 8.9 * self.sv[i] + 60.0 * (sl + sr - 2.0 * s[i])) * h)
                        .clamp(-60.0, 60.0);
                    self.yv[i] = (self.yv[i]
                        + (-150.0 * (y[i] - ty[i]) - 9.3 * self.yv[i] + 40.0 * (yl + yr - 2.0 * y[i])) * h)
                        .clamp(-400.0, 400.0);
                    self.xv[i] = (self.xv[i]
                        + (-130.0 * (self.x[i] - tx[i]) - 13.7 * self.xv[i]) * h)
                        .clamp(-400.0, 400.0);
                }
                for i in 0..DOTS {
                    self.s[i] = (self.s[i] + self.sv[i] * h).clamp(-0.2, MAX_SCALE + 0.4);
                    self.y[i] = (self.y[i] + self.yv[i] * h).clamp(Y_MIN - 6.0, Y_MAX + 6.0);
                    self.x[i] += self.xv[i] * h;
                    self.b[i] += (tb[i] - self.b[i]) * (1.0 - (-h * 12.0).exp());
                }
            }
        }
        self.last_t = Some(t);

        frame.visible = true;
        frame.alpha = smooth_f32(u / 0.22) * (1.0 - release).clamp(0.0, 1.0);
        frame.glow = energy * (0.4 + 0.6 * grip);
        for i in 0..DOTS {
            frame.dots[i] = Droplet {
                x: DOTS_WIDTH * 0.5 + self.x[i],
                y: DOTS_CY + self.y[i],
                r: (self.s[i].max(0.0) * DOT_R0).min(DOT_R0 * MAX_SCALE),
                b: self.b[i].clamp(0.0, 1.0),
            };
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn break_dots_animate_and_hide_outside_window() {
        let mut model = BreakDotsModel::new();
        assert!(!model.step(1.0, 0.016, 5.0, 12.0, false).visible);
        let mid = model.step(8.5, 0.016, 5.0, 12.0, false);
        assert!(mid.visible);
        assert!(mid.alpha > 0.5);
        assert!(mid.dots[0].r > 0.0);
        assert!(!model.step(13.0, 0.016, 5.0, 12.0, false).visible);
    }

    #[test]
    fn timing_helpers_match_electron_thresholds() {
        let w = LyricWord {
            start_secs: 1.0,
            end_secs: Some(3.0),
            text: "oh".into(),
        };
        assert!(can_grow(&w));
        assert!((unit_progress(&w, 2.0) - 0.5).abs() < 1e-6);
        assert!(unit_lift(&w, 2.0) > 0.9);
    }
}
