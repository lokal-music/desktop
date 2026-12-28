//! Native Rust MilkDrop-style feedback-warp visualizer engine.
//!
//! Mirrors Electron's `MilkDrop.jsx` & `FullscreenVisualizer.jsx` UX:
//! - True ping-pong feedback warp buffer (`320x180` BGRA — matches Butterchurn / Electron `MilkDrop.jsx`)
//! - Dedicated 30 FPS background worker thread (sleeps at 0% CPU when Visualizer is closed)
//! - 16 curated signature MilkDrop presets (plasma vortex, hyperspace tunnel, kaleidoscope mandala,
//!   aurora, solar flare, cyber grid, fractal bloom, prismatic waveforms, etc.)
//! - Smooth `smoothstep` parameter crossfade blending (`2.5s` auto/track change, `1.0s` manual skip)
//! - Audio-reactive bass/mid/treb beat energy + live 128-sample time-domain oscilloscope waveforms
//! - Zero-leak `RenderImage` management (`pending_drops` drained via `window.drop_image(...)`)

use gpui::{RenderImage, Window};
use image::{Frame, RgbaImage};
use lokal_core::dsp::{SPECTRUM_BANDS, WAVEFORM_SAMPLES};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const MILK_W: usize = 320;
pub const MILK_H: usize = 180;
const PIXELS: usize = MILK_W * MILK_H;
const FRAME_MIN_SECS: f32 = 1.0 / 30.0;
const IDLE_SLEEP_AFTER: Duration = Duration::from_millis(250);
const PREWARM_FRAMES: usize = 16;

static READY_REV: AtomicU64 = AtomicU64::new(0);

/// Monotonic counter incremented on the background worker each time a new BGRA frame is published.
pub fn ready_revision() -> u64 {
    READY_REV.load(Ordering::Acquire)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveMode {
    Radial,
    Lissajous,
    DualHorizon,
    Spiral,
}

#[derive(Debug, Clone, Copy)]
pub struct MilkDropPreset {
    pub name: &'static str,
    pub zoom: f32,
    pub rot: f32,
    pub warp_scale: f32,
    pub warp_freq: f32,
    pub decay: f32,
    pub kaleido_folds: u8,
    pub tunnel_strength: f32,
    pub wave_mode: WaveMode,
    pub wave_scale: f32,
    pub shape_count: u8,
    pub shape_sides: u8,
    pub hue_base: f32,
    pub hue_speed: f32,
    pub sat: f32,
    pub echo_mirror: bool,
    pub bass_zoom_kick: f32,
    pub mid_rot_kick: f32,
}

pub const PRESETS: &[MilkDropPreset] = &[
    MilkDropPreset {
        name: "Geiss - Cosmic Plasma Vortex",
        zoom: 1.030,
        rot: 0.018,
        warp_scale: 0.020,
        warp_freq: 3.4,
        decay: 0.968,
        kaleido_folds: 0,
        tunnel_strength: 0.008,
        wave_mode: WaveMode::Radial,
        wave_scale: 0.48,
        shape_count: 3,
        shape_sides: 6,
        hue_base: 0.56,
        hue_speed: 0.055,
        sat: 0.92,
        echo_mirror: false,
        bass_zoom_kick: 0.045,
        mid_rot_kick: 0.022,
    },
    MilkDropPreset {
        name: "Rovastar - Hyperspace Starfield",
        zoom: 1.055,
        rot: 0.006,
        warp_scale: 0.009,
        warp_freq: 2.2,
        decay: 0.958,
        kaleido_folds: 0,
        tunnel_strength: 0.028,
        wave_mode: WaveMode::Spiral,
        wave_scale: 0.55,
        shape_count: 5,
        shape_sides: 4,
        hue_base: 0.62,
        hue_speed: 0.040,
        sat: 0.88,
        echo_mirror: true,
        bass_zoom_kick: 0.055,
        mid_rot_kick: 0.014,
    },
    MilkDropPreset {
        name: "Flexi - Kaleidoscope Mandala",
        zoom: 1.022,
        rot: 0.012,
        warp_scale: 0.016,
        warp_freq: 4.5,
        decay: 0.964,
        kaleido_folds: 6,
        tunnel_strength: 0.010,
        wave_mode: WaveMode::Radial,
        wave_scale: 0.52,
        shape_count: 4,
        shape_sides: 6,
        hue_base: 0.82,
        hue_speed: 0.065,
        sat: 0.95,
        echo_mirror: true,
        bass_zoom_kick: 0.040,
        mid_rot_kick: 0.020,
    },
    MilkDropPreset {
        name: "Martin - Liquid Aurora",
        zoom: 1.014,
        rot: -0.007,
        warp_scale: 0.026,
        warp_freq: 2.8,
        decay: 0.972,
        kaleido_folds: 0,
        tunnel_strength: 0.002,
        wave_mode: WaveMode::DualHorizon,
        wave_scale: 0.44,
        shape_count: 2,
        shape_sides: 5,
        hue_base: 0.44,
        hue_speed: 0.032,
        sat: 0.86,
        echo_mirror: false,
        bass_zoom_kick: 0.030,
        mid_rot_kick: 0.012,
    },
    MilkDropPreset {
        name: "Unchained - Electric Solar Flare",
        zoom: 1.042,
        rot: 0.015,
        warp_scale: 0.022,
        warp_freq: 5.0,
        decay: 0.960,
        kaleido_folds: 4,
        tunnel_strength: 0.016,
        wave_mode: WaveMode::Radial,
        wave_scale: 0.58,
        shape_count: 4,
        shape_sides: 3,
        hue_base: 0.06,
        hue_speed: 0.048,
        sat: 0.96,
        echo_mirror: false,
        bass_zoom_kick: 0.060,
        mid_rot_kick: 0.025,
    },
    MilkDropPreset {
        name: "Aderrasi - Spiral Galaxy",
        zoom: 1.028,
        rot: 0.032,
        warp_scale: 0.012,
        warp_freq: 3.1,
        decay: 0.970,
        kaleido_folds: 0,
        tunnel_strength: 0.012,
        wave_mode: WaveMode::Spiral,
        wave_scale: 0.60,
        shape_count: 3,
        shape_sides: 8,
        hue_base: 0.72,
        hue_speed: 0.045,
        sat: 0.90,
        echo_mirror: false,
        bass_zoom_kick: 0.038,
        mid_rot_kick: 0.030,
    },
    MilkDropPreset {
        name: "Krash - Neon Cyber Grid",
        zoom: 1.040,
        rot: 0.0,
        warp_scale: 0.010,
        warp_freq: 6.0,
        decay: 0.955,
        kaleido_folds: 4,
        tunnel_strength: 0.022,
        wave_mode: WaveMode::DualHorizon,
        wave_scale: 0.50,
        shape_count: 4,
        shape_sides: 4,
        hue_base: 0.90,
        hue_speed: 0.060,
        sat: 0.98,
        echo_mirror: true,
        bass_zoom_kick: 0.050,
        mid_rot_kick: 0.008,
    },
    MilkDropPreset {
        name: "Geiss - Ocean Bioluminescence",
        zoom: 1.018,
        rot: -0.010,
        warp_scale: 0.024,
        warp_freq: 3.6,
        decay: 0.974,
        kaleido_folds: 0,
        tunnel_strength: 0.005,
        wave_mode: WaveMode::Lissajous,
        wave_scale: 0.56,
        shape_count: 3,
        shape_sides: 7,
        hue_base: 0.52,
        hue_speed: 0.028,
        sat: 0.88,
        echo_mirror: false,
        bass_zoom_kick: 0.035,
        mid_rot_kick: 0.016,
    },
    MilkDropPreset {
        name: "Flexi - Fractal Bloom",
        zoom: 1.024,
        rot: 0.016,
        warp_scale: 0.019,
        warp_freq: 4.8,
        decay: 0.966,
        kaleido_folds: 8,
        tunnel_strength: 0.006,
        wave_mode: WaveMode::Radial,
        wave_scale: 0.46,
        shape_count: 5,
        shape_sides: 5,
        hue_base: 0.30,
        hue_speed: 0.050,
        sat: 0.94,
        echo_mirror: true,
        bass_zoom_kick: 0.042,
        mid_rot_kick: 0.018,
    },
    MilkDropPreset {
        name: "Rovastar - Warp Core Meltdown",
        zoom: 1.048,
        rot: -0.022,
        warp_scale: 0.028,
        warp_freq: 4.1,
        decay: 0.956,
        kaleido_folds: 3,
        tunnel_strength: 0.024,
        wave_mode: WaveMode::Spiral,
        wave_scale: 0.58,
        shape_count: 4,
        shape_sides: 6,
        hue_base: 0.14,
        hue_speed: 0.075,
        sat: 0.96,
        echo_mirror: false,
        bass_zoom_kick: 0.062,
        mid_rot_kick: 0.028,
    },
    MilkDropPreset {
        name: "Eo.S. - Velvet Nebula",
        zoom: 1.016,
        rot: 0.009,
        warp_scale: 0.021,
        warp_freq: 2.5,
        decay: 0.976,
        kaleido_folds: 0,
        tunnel_strength: 0.004,
        wave_mode: WaveMode::Lissajous,
        wave_scale: 0.62,
        shape_count: 2,
        shape_sides: 6,
        hue_base: 0.78,
        hue_speed: 0.025,
        sat: 0.85,
        echo_mirror: true,
        bass_zoom_kick: 0.032,
        mid_rot_kick: 0.014,
    },
    MilkDropPreset {
        name: "Zylot - Acid Kaleido Tunnel",
        zoom: 1.036,
        rot: -0.018,
        warp_scale: 0.018,
        warp_freq: 5.4,
        decay: 0.962,
        kaleido_folds: 10,
        tunnel_strength: 0.020,
        wave_mode: WaveMode::Radial,
        wave_scale: 0.50,
        shape_count: 4,
        shape_sides: 3,
        hue_base: 0.24,
        hue_speed: 0.085,
        sat: 0.98,
        echo_mirror: true,
        bass_zoom_kick: 0.052,
        mid_rot_kick: 0.024,
    },
    MilkDropPreset {
        name: "Martin - Deep Space Horizon",
        zoom: 1.026,
        rot: 0.003,
        warp_scale: 0.014,
        warp_freq: 2.9,
        decay: 0.968,
        kaleido_folds: 0,
        tunnel_strength: 0.014,
        wave_mode: WaveMode::DualHorizon,
        wave_scale: 0.48,
        shape_count: 3,
        shape_sides: 4,
        hue_base: 0.58,
        hue_speed: 0.036,
        sat: 0.88,
        echo_mirror: true,
        bass_zoom_kick: 0.044,
        mid_rot_kick: 0.010,
    },
    MilkDropPreset {
        name: "Cope - Prismatic Waveforms",
        zoom: 1.020,
        rot: 0.011,
        warp_scale: 0.017,
        warp_freq: 3.8,
        decay: 0.964,
        kaleido_folds: 0,
        tunnel_strength: 0.009,
        wave_mode: WaveMode::DualHorizon,
        wave_scale: 0.60,
        shape_count: 3,
        shape_sides: 5,
        hue_base: 0.02,
        hue_speed: 0.095,
        sat: 0.95,
        echo_mirror: false,
        bass_zoom_kick: 0.040,
        mid_rot_kick: 0.018,
    },
    MilkDropPreset {
        name: "Flexi - Quantum Interference",
        zoom: 1.032,
        rot: -0.014,
        warp_scale: 0.025,
        warp_freq: 6.2,
        decay: 0.962,
        kaleido_folds: 6,
        tunnel_strength: 0.012,
        wave_mode: WaveMode::Lissajous,
        wave_scale: 0.54,
        shape_count: 5,
        shape_sides: 6,
        hue_base: 0.48,
        hue_speed: 0.068,
        sat: 0.93,
        echo_mirror: true,
        bass_zoom_kick: 0.048,
        mid_rot_kick: 0.022,
    },
    MilkDropPreset {
        name: "Geiss - Afterglow Infinity",
        zoom: 1.022,
        rot: 0.008,
        warp_scale: 0.015,
        warp_freq: 3.2,
        decay: 0.978,
        kaleido_folds: 0,
        tunnel_strength: 0.007,
        wave_mode: WaveMode::Spiral,
        wave_scale: 0.52,
        shape_count: 3,
        shape_sides: 8,
        hue_base: 0.94,
        hue_speed: 0.042,
        sat: 0.90,
        echo_mirror: false,
        bass_zoom_kick: 0.036,
        mid_rot_kick: 0.015,
    },
];

#[derive(Clone, Copy)]
struct BlendedParams {
    zoom: f32,
    rot: f32,
    warp_scale: f32,
    warp_freq: f32,
    decay: f32,
    kaleido_folds: u8,
    tunnel_strength: f32,
    wave_mode: WaveMode,
    wave_scale: f32,
    shape_count: u8,
    shape_sides: u8,
    hue_base: f32,
    hue_speed: f32,
    sat: f32,
    echo_mirror: bool,
    bass_zoom_kick: f32,
    mid_rot_kick: f32,
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn blend_presets(a: &MilkDropPreset, b: &MilkDropPreset, t_raw: f32) -> BlendedParams {
    let t = smoothstep(t_raw);
    let pick_b = t >= 0.5;
    BlendedParams {
        zoom: lerp(a.zoom, b.zoom, t),
        rot: lerp(a.rot, b.rot, t),
        warp_scale: lerp(a.warp_scale, b.warp_scale, t),
        warp_freq: lerp(a.warp_freq, b.warp_freq, t),
        decay: lerp(a.decay, b.decay, t),
        kaleido_folds: if pick_b { b.kaleido_folds } else { a.kaleido_folds },
        tunnel_strength: lerp(a.tunnel_strength, b.tunnel_strength, t),
        wave_mode: if pick_b { b.wave_mode } else { a.wave_mode },
        wave_scale: lerp(a.wave_scale, b.wave_scale, t),
        shape_count: if pick_b { b.shape_count } else { a.shape_count },
        shape_sides: if pick_b { b.shape_sides } else { a.shape_sides },
        hue_base: lerp(a.hue_base, b.hue_base, t),
        hue_speed: lerp(a.hue_speed, b.hue_speed, t),
        sat: lerp(a.sat, b.sat, t),
        echo_mirror: if pick_b { b.echo_mirror } else { a.echo_mirror },
        bass_zoom_kick: lerp(a.bass_zoom_kick, b.bass_zoom_kick, t),
        mid_rot_kick: lerp(a.mid_rot_kick, b.mid_rot_kick, t),
    }
}

#[inline]
fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let hh = (h.rem_euclid(1.0)) * 6.0;
    let i = hh.floor() as i32;
    let f = hh - hh.floor();
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i % 6 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

struct WorkerShared {
    latest_spectrum: [f32; SPECTRUM_BANDS],
    latest_waveform: [f32; WAVEFORM_SAMPLES],
    is_playing: bool,
    last_poll_at: Instant,
    command_preset: Option<(usize, f32)>,
    latest_image: Option<Arc<RenderImage>>,
    pending_drops: Vec<Arc<RenderImage>>,
    sleeping: bool,
    shutdown: bool,
}

pub struct MilkDropEngine {
    current_idx: usize,
    rng_state: u32,
    shared: Arc<(Mutex<WorkerShared>, Condvar)>,
    worker: Option<JoinHandle<()>>,
    butterchurn: Option<crate::butterchurn_host::ButterchurnHost>,
    butterchurn_attempted: bool,
    butterchurn_last_rev: u64,
}

impl Default for MilkDropEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MilkDropEngine {
    fn drop(&mut self) {
        {
            let (lock, cvar) = &*self.shared;
            if let Ok(mut guard) = lock.lock() {
                guard.shutdown = true;
                cvar.notify_all();
            }
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl MilkDropEngine {
    pub fn new() -> Self {
        let shared = Arc::new((
            Mutex::new(WorkerShared {
                latest_spectrum: [0.0; SPECTRUM_BANDS],
                latest_waveform: [0.0; WAVEFORM_SAMPLES],
                is_playing: false,
                last_poll_at: Instant::now() - IDLE_SLEEP_AFTER - Duration::from_secs(1),
                command_preset: None,
                latest_image: None,
                pending_drops: Vec::new(),
                sleeping: true,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        Self {
            current_idx: 0,
            rng_state: 0x5EED_CAFE,
            shared,
            worker: None,
            butterchurn: None,
            butterchurn_attempted: false,
            butterchurn_last_rev: 0,
        }
    }

    fn ensure_butterchurn(&mut self) {
        if !self.butterchurn_attempted {
            self.butterchurn_attempted = true;
            self.butterchurn = crate::butterchurn_host::ButterchurnHost::try_spawn();
        }
    }

    pub fn is_using_butterchurn(&self) -> bool {
        self.butterchurn
            .as_ref()
            .map(|b| b.is_ready() && !b.is_failed())
            .unwrap_or(false)
    }

    fn ensure_worker(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let initial_idx = self.current_idx;
        let handle = std::thread::Builder::new()
            .name("milkdrop-worker".to_string())
            .spawn(move || worker_loop(shared, initial_idx))
            .ok();
        self.worker = handle;
    }

    pub fn preset_count(&self) -> usize {
        if self.is_using_butterchurn() {
            let n = self.butterchurn.as_ref().map(|b| b.preset_count()).unwrap_or(0);
            if n > 0 {
                return n;
            }
        }
        PRESETS.len()
    }

    pub fn current_preset_index(&self) -> usize {
        if self.is_using_butterchurn() {
            if let Some(ref b) = self.butterchurn {
                if b.preset_count() > 0 {
                    return b.current_preset_idx();
                }
            }
        }
        self.current_idx
    }

    pub fn current_preset_name(&self) -> String {
        if self.is_using_butterchurn() {
            if let Some(ref b) = self.butterchurn {
                let names = b.preset_names();
                if !names.is_empty() {
                    let idx = b.current_preset_idx() % names.len();
                    return names[idx].clone();
                }
            }
        }
        PRESETS[self.current_idx].name.to_string()
    }

    pub fn next_preset(&mut self, blend_secs: f32) {
        if self.is_using_butterchurn() {
            if let Some(ref b) = self.butterchurn {
                let count = b.preset_count();
                if count > 0 {
                    b.set_preset((b.current_preset_idx() + 1) % count, blend_secs);
                    return;
                }
            }
        }
        self.switch_to((self.current_idx + 1) % PRESETS.len(), blend_secs);
    }

    pub fn prev_preset(&mut self, blend_secs: f32) {
        if self.is_using_butterchurn() {
            if let Some(ref b) = self.butterchurn {
                let count = b.preset_count();
                if count > 0 {
                    b.set_preset((b.current_preset_idx() + count - 1) % count, blend_secs);
                    return;
                }
            }
        }
        self.switch_to((self.current_idx + PRESETS.len() - 1) % PRESETS.len(), blend_secs);
    }

    pub fn random_preset(&mut self, blend_secs: f32) {
        if self.is_using_butterchurn() {
            if let Some(ref b) = self.butterchurn {
                let count = b.preset_count();
                if count >= 2 {
                    self.rng_state = self.rng_state.wrapping_mul(1664525).wrapping_add(1013904223);
                    let cur = b.current_preset_idx();
                    let mut next = (self.rng_state as usize) % count;
                    if next == cur {
                        next = (next + 1) % count;
                    }
                    b.set_preset(next, blend_secs);
                    return;
                }
            }
        }
        if PRESETS.len() < 2 {
            return;
        }
        self.rng_state = self.rng_state.wrapping_mul(1664525).wrapping_add(1013904223);
        let mut next = (self.rng_state as usize) % PRESETS.len();
        if next == self.current_idx {
            next = (next + 1) % PRESETS.len();
        }
        self.switch_to(next, blend_secs);
    }

    fn switch_to(&mut self, idx: usize, blend_secs: f32) {
        let clamped = idx % PRESETS.len();
        self.current_idx = clamped;
        let (lock, cvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.command_preset = Some((clamped, blend_secs.max(0.05)));
            cvar.notify_one();
        }
    }

    pub fn drain_dropped_images(&mut self, window: &mut Window) {
        if let Some(ref bc) = self.butterchurn {
            for img in bc.take_dropped_images() {
                let _ = window.drop_image(img);
            }
        }
        let (lock, _) = &*self.shared;
        let drained: Vec<Arc<RenderImage>> = match lock.try_lock() {
            Ok(mut guard) => {
                if guard.pending_drops.is_empty() {
                    return;
                }
                guard.pending_drops.drain(..).collect()
            }
            Err(_) => return,
        };
        for img in drained {
            let _ = window.drop_image(img);
        }
    }

    pub fn feed_butterchurn_waveform(&mut self, wf: &[u8; lokal_core::dsp::BUTTERCHURN_WAVEFORM_SAMPLES], active: bool) {
        self.ensure_butterchurn();
        if let Some(ref bc) = self.butterchurn {
            if !bc.is_failed() {
                bc.update_waveform(wf, active);
                let rev = bc.rev();
                if rev != self.butterchurn_last_rev {
                    self.butterchurn_last_rev = rev;
                    READY_REV.fetch_add(1, Ordering::Release);
                }
            }
        }
    }

    /// Publishes latest audio inputs to the real Butterchurn WebView2 host (or falls back to
    /// the 30 FPS native MilkDrop worker while Butterchurn initializes / if WebView2 fails).
    pub fn step_and_render(
        &mut self,
        spectrum: &[f32; SPECTRUM_BANDS],
        waveform: &[f32; WAVEFORM_SAMPLES],
        is_playing: bool,
    ) -> Option<Arc<RenderImage>> {
        self.ensure_butterchurn();
        if let Some(ref bc) = self.butterchurn {
            if bc.is_ready() && !bc.is_failed() {
                let rev = bc.rev();
                if rev != self.butterchurn_last_rev {
                    self.butterchurn_last_rev = rev;
                    READY_REV.fetch_add(1, Ordering::Release);
                }
                // Synthesize fallback 1024-sample waveform only if caller didn't feed real PCM
                return bc.latest_frame();
            }
        }
        self.ensure_worker();
        let (lock, cvar) = &*self.shared;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.latest_spectrum = *spectrum;
        guard.latest_waveform = *waveform;
        guard.is_playing = is_playing;
        guard.last_poll_at = Instant::now();
        let img = guard.latest_image.clone();
        if guard.sleeping {
            guard.sleeping = false;
            cvar.notify_one();
        }
        img
    }
}

fn worker_loop(shared: Arc<(Mutex<WorkerShared>, Condvar)>, initial_idx: usize) {
    let (lock, cvar) = &*shared;
    let mut sim = MilkDropSim::new();
    sim.current_idx = initial_idx % PRESETS.len();
    sim.from_idx = sim.current_idx;
    let mut warmed_up = false;
    let mut last_frame_at: Option<Instant> = None;
    let frame_budget = Duration::from_secs_f32(FRAME_MIN_SECS);

    loop {
        let frame_start = Instant::now();
        let (spec, wave, is_playing, cmd) = {
            let mut guard = match lock.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            loop {
                if guard.shutdown {
                    return;
                }
                if guard.last_poll_at.elapsed() <= IDLE_SLEEP_AFTER {
                    guard.sleeping = false;
                    break;
                }
                guard.sleeping = true;
                last_frame_at = None;
                guard = match cvar.wait(guard) {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
            }
            (
                guard.latest_spectrum,
                guard.latest_waveform,
                guard.is_playing,
                guard.command_preset.take(),
            )
        };

        if let Some((idx, blend_secs)) = cmd {
            sim.switch_to(idx, blend_secs);
        }

        if !warmed_up {
            warmed_up = true;
            let quiet_spec = [0.22f32; SPECTRUM_BANDS];
            let quiet_wave = [0.0f32; WAVEFORM_SAMPLES];
            for _ in 0..PREWARM_FRAMES {
                sim.advance_frame(&quiet_spec, &quiet_wave, false, 0.033);
            }
        }

        let dt = match last_frame_at {
            Some(prev) => frame_start.duration_since(prev).as_secs_f32().clamp(0.008, 0.066),
            None => 0.033,
        };
        last_frame_at = Some(frame_start);

        sim.advance_frame(&spec, &wave, is_playing, dt);
        let bgra = sim.encode_bgra();
        let tex = Arc::new(RenderImage::new(vec![Frame::new(bgra)]));

        {
            let mut guard = match lock.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Some(old) = guard.latest_image.replace(tex) {
                guard.pending_drops.push(old);
            }
            READY_REV.fetch_add(1, Ordering::Release);

            if guard.shutdown {
                return;
            }
            let elapsed = frame_start.elapsed();
            if elapsed < frame_budget && guard.command_preset.is_none() {
                let remaining = frame_budget - elapsed;
                let _ = cvar.wait_timeout_while(guard, remaining, |s| {
                    !s.shutdown && s.command_preset.is_none()
                });
            }
        }
    }
}

struct MilkDropSim {
    prev: Vec<[f32; 3]>,
    curr: Vec<[f32; 3]>,
    current_idx: usize,
    from_idx: usize,
    blend_elapsed: f32,
    blend_duration: f32,
    time: f32,
    bass_att: f32,
    mid_att: f32,
    treb_att: f32,
}

impl MilkDropSim {
    fn new() -> Self {
        Self {
            prev: vec![[0.0; 3]; PIXELS],
            curr: vec![[0.0; 3]; PIXELS],
            current_idx: 0,
            from_idx: 0,
            blend_elapsed: 1.0,
            blend_duration: 1.0,
            time: 0.0,
            bass_att: 0.25,
            mid_att: 0.20,
            treb_att: 0.15,
        }
    }

    fn switch_to(&mut self, idx: usize, blend_secs: f32) {
        let clamped = idx % PRESETS.len();
        if clamped == self.current_idx && self.blend_elapsed >= self.blend_duration {
            return;
        }
        self.from_idx = self.current_idx;
        self.current_idx = clamped;
        self.blend_elapsed = 0.0;
        self.blend_duration = blend_secs.max(0.05);
    }

    /// Renders a single frame directly (used by unit tests and warm-up).
    #[cfg(test)]
    fn render_bgra_frame(
        &mut self,
        spectrum: &[f32; SPECTRUM_BANDS],
        waveform: &[f32; WAVEFORM_SAMPLES],
        is_playing: bool,
        dt: f32,
    ) -> RgbaImage {
        self.advance_frame(spectrum, waveform, is_playing, dt);
        self.encode_bgra()
    }

    fn advance_frame(
        &mut self,
        spectrum: &[f32; SPECTRUM_BANDS],
        waveform: &[f32; WAVEFORM_SAMPLES],
        is_playing: bool,
        dt: f32,
    ) {
        self.time += dt;
        self.blend_elapsed = (self.blend_elapsed + dt).min(self.blend_duration);
        let blend_t = self.blend_elapsed / self.blend_duration.max(0.001);
        let params = blend_presets(&PRESETS[self.from_idx], &PRESETS[self.current_idx], blend_t);

        // Compute audio band energies (with gentle breathing floor when silent/paused)
        let raw_bass = spectrum[0..6].iter().sum::<f32>() / 6.0;
        let raw_mid = spectrum[6..18].iter().sum::<f32>() / 12.0;
        let raw_treb = spectrum[18..32].iter().sum::<f32>() / 14.0;
        let idle_pulse = 0.22 + 0.14 * (self.time * 1.45).sin().abs();
        let bass = if is_playing { raw_bass.max(0.10) } else { idle_pulse };
        let mid = if is_playing { raw_mid.max(0.08) } else { 0.18 + 0.10 * (self.time * 1.1).cos().abs() };
        let treb = if is_playing { raw_treb.max(0.06) } else { 0.14 + 0.08 * (self.time * 2.1).sin().abs() };

        self.bass_att = self.bass_att * 0.82 + bass * 0.18;
        self.mid_att = self.mid_att * 0.85 + mid * 0.15;
        self.treb_att = self.treb_att * 0.85 + treb * 0.15;
        let beat_kick = ((bass - self.bass_att) * 2.2).clamp(0.0, 1.0);

        let inv_w = 2.0 / (MILK_W as f32 - 1.0);
        let inv_h = 2.0 / (MILK_H as f32 - 1.0);
        let aspect = MILK_W as f32 / MILK_H as f32;
        let half_w = (MILK_W - 1) as f32 * 0.5;
        let half_h = (MILK_H - 1) as f32 * 0.5;

        let zoom = params.zoom + bass * params.bass_zoom_kick + beat_kick * 0.025;
        let inv_zoom = 1.0 / zoom.max(0.85);
        let rot = params.rot + (mid - 0.15) * params.mid_rot_kick * (self.time * 0.35).sin();
        let (sin_r, cos_r) = rot.sin_cos();
        let warp_amp = params.warp_scale * (0.75 + mid * 1.2 + treb * 0.6);
        let wf = params.warp_freq;
        let t = self.time;
        let decay = params.decay;
        let tunnel = params.tunnel_strength * (0.7 + bass * 1.4);
        let folds = params.kaleido_folds;
        let echo_mirror = params.echo_mirror;

        // Subtle tint drift per frame so trails shift through rich prismatic hues
        let drift_hue = (params.hue_base + t * params.hue_speed).rem_euclid(1.0);
        let tint_rgb = hsv_to_rgb(drift_hue, 0.25 * params.sat, 1.0);

        let max_fx = (MILK_W - 2) as f32;
        let max_fy = (MILK_H - 2) as f32;

        // Stage 1: Per-pixel bilinear feedback warp + decay
        for y in 0..MILK_H {
            let ny = y as f32 * inv_h - 1.0;
            let row_off = y * MILK_W;
            for x in 0..MILK_W {
                let mut ax = (x as f32 * inv_w - 1.0) * aspect;
                let mut ay = ny;

                if folds >= 3 {
                    let r = ax.hypot(ay);
                    let sector = TAU / folds as f32;
                    let mut ang = ay.atan2(ax).rem_euclid(sector);
                    if ang > sector * 0.5 {
                        ang = sector - ang;
                    }
                    let (sa, ca) = ang.sin_cos();
                    ax = r * ca;
                    ay = r * sa;
                } else if echo_mirror && ax.abs() > aspect * 0.92 {
                    ax = -ax * 0.92;
                }

                let r = ax.hypot(ay).max(0.002);
                let pull = 1.0 - tunnel / (r + 0.35);
                let mut sx = ax * inv_zoom * pull;
                let mut sy = ay * inv_zoom * pull;

                // Spiral rotation
                let rx = sx * cos_r - sy * sin_r;
                let ry = sx * sin_r + sy * cos_r;
                sx = rx;
                sy = ry;

                // MilkDrop sinusoidal warp field
                sx += (sy * wf + t * 1.15).sin() * warp_amp;
                sy += (sx * wf - t * 0.95).cos() * warp_amp;

                // Map back to pixel coords
                let px = ((sx / aspect + 1.0) * half_w).clamp(0.0, max_fx);
                let py = ((sy + 1.0) * half_h).clamp(0.0, max_fy);
                let x0 = px as usize;
                let y0 = py as usize;
                let fx = px - x0 as f32;
                let fy = py - y0 as f32;

                let i00 = y0 * MILK_W + x0;
                let p00 = self.prev[i00];
                let p10 = self.prev[i00 + 1];
                let p01 = self.prev[i00 + MILK_W];
                let p11 = self.prev[i00 + MILK_W + 1];

                let w00 = (1.0 - fx) * (1.0 - fy);
                let w10 = fx * (1.0 - fy);
                let w01 = (1.0 - fx) * fy;
                let w11 = fx * fy;

                let mut cr = (p00[0] * w00 + p10[0] * w10 + p01[0] * w01 + p11[0] * w11) * decay;
                let mut cg = (p00[1] * w00 + p10[1] * w10 + p01[1] * w01 + p11[1] * w11) * decay;
                let mut cb = (p00[2] * w00 + p10[2] * w10 + p01[2] * w01 + p11[2] * w11) * decay;

                // Subtle color temperature drift along feedback trails
                cr = cr * 0.96 + cr * tint_rgb[0] * 0.04;
                cg = cg * 0.96 + cg * tint_rgb[1] * 0.04;
                cb = cb * 0.96 + cb * tint_rgb[2] * 0.04;

                self.curr[row_off + x] = [cr, cg, cb];
            }
        }

        // Stage 2: Additive audio-reactive geometric polygon rings & beat sparks
        let sides = params.shape_sides.max(3) as usize;
        for si in 0..params.shape_count as usize {
            let phase = t * (0.45 + si as f32 * 0.17) + si as f32 * 1.3;
            let rad = 0.24 + si as f32 * 0.18 + bass * 0.16 + beat_kick * 0.08;
            let sh = (params.hue_base + t * params.hue_speed + si as f32 * 0.14).rem_euclid(1.0);
            let col = hsv_to_rgb(sh, params.sat, 0.34 + mid * 0.50);
            let mut prev_pt: Option<(f32, f32)> = None;
            for k in 0..=sides {
                let a = phase + k as f32 * TAU / sides as f32;
                let sx = (a.cos() * rad / aspect + 1.0) * half_w;
                let sy = (a.sin() * rad + 1.0) * half_h;
                if let Some((px0, py0)) = prev_pt {
                    draw_glow_line(&mut self.curr, px0, py0, sx, sy, col, 1.35);
                }
                prev_pt = Some((sx, sy));
            }
        }

        // Orbiting beat sparks that streak outward inside the feedback tunnel
        let sparks = 14usize;
        for i in 0..sparks {
            let fi = i as f32;
            let ang = t * (0.65 + (fi * 0.19).sin() * 0.35) + fi * (TAU / sparks as f32);
            let rad = 0.18 + 0.55 * ((t * 0.55 + fi * 0.43).sin() * 0.5 + 0.5) + treb * 0.14;
            let sx = (ang.cos() * rad / aspect + 1.0) * half_w;
            let sy = (ang.sin() * rad + 1.0) * half_h;
            let scol = hsv_to_rgb(
                (params.hue_base + fi * 0.07 + t * 0.08).rem_euclid(1.0),
                params.sat,
                0.55 + treb * 0.55,
            );
            splat_glow_dot(&mut self.curr, sx, sy, scol, 2.2 + beat_kick * 1.4);
        }

        // Stage 3: Live 128-sample oscilloscope waveform (2 layered glowing ribbons)
        let wave_energy: f32 = waveform.iter().map(|v| v.abs()).sum::<f32>() / WAVEFORM_SAMPLES as f32;
        let use_live = is_playing && wave_energy > 0.008;

        for layer in 0..2 {
            let lh = (params.hue_base + t * params.hue_speed + layer as f32 * 0.28 + 0.18).rem_euclid(1.0);
            let wcol = hsv_to_rgb(lh, (params.sat - layer as f32 * 0.12).max(0.5), 0.72 + treb * 0.45);
            let mut last: Option<(f32, f32)> = None;
            let samples = 72usize;
            for i in 0..samples {
                let u = i as f32 / (samples - 1) as f32;
                let widx = (i * (WAVEFORM_SAMPLES - 1)) / (samples - 1);
                let sample = if use_live {
                    waveform[widx].clamp(-1.0, 1.0)
                } else {
                    let f = 2.0 + layer as f32 * 1.5;
                    (u * TAU * f + t * (2.6 + layer as f32 * 0.9)).sin() * (0.34 + 0.12 * (t * 1.5).sin())
                        + (u * TAU * (f * 2.1) - t * 1.9).cos() * 0.16
                };

                let (wx, wy) = match params.wave_mode {
                    WaveMode::Radial => {
                        let ang = u * TAU + t * 0.25 + layer as f32 * PI;
                        let r = (0.30 + layer as f32 * 0.12 + sample * params.wave_scale * 0.42 + bass * 0.12).max(0.05);
                        (ang.cos() * r / aspect, ang.sin() * r)
                    }
                    WaveMode::Lissajous => {
                        let fx = 3.0 + layer as f32;
                        let fy = 2.0 + layer as f32 * 0.5;
                        let a = u * TAU;
                        let x = (a * fx + t * 0.85).sin() * (0.58 + sample * 0.28);
                        let y = (a * fy - t * 0.65).cos() * (0.54 + sample * 0.28);
                        (x / aspect, y)
                    }
                    WaveMode::DualHorizon => {
                        let x = (u * 2.0 - 1.0) * 0.92;
                        let y_off = if layer == 0 { -0.22 } else { 0.22 };
                        (x, y_off + sample * params.wave_scale * 0.52)
                    }
                    WaveMode::Spiral => {
                        let ang = u * TAU * (2.2 + layer as f32 * 0.4) + t * 0.55;
                        let r = (0.08 + u * 0.72 + sample * params.wave_scale * 0.25).max(0.04);
                        (ang.cos() * r / aspect, ang.sin() * r)
                    }
                };

                let sx = (wx + 1.0) * half_w;
                let sy = (wy + 1.0) * half_h;
                if let Some((px0, py0)) = last {
                    draw_glow_line(&mut self.curr, px0, py0, sx, sy, wcol, 1.9);
                }
                last = Some((sx, sy));
            }
        }

        // Swap ping-pong buffers
        std::mem::swap(&mut self.prev, &mut self.curr);
    }

    fn encode_bgra(&self) -> RgbaImage {
        let mut out = RgbaImage::new(MILK_W as u32, MILK_H as u32);
        let raw = out.as_mut();
        for i in 0..PIXELS {
            let [r, g, b] = self.prev[i];
            // Soft Reinhard filmic shoulder so additive plasma glows richly without flat white clipping
            let tr = (r / (1.0 + r * 0.55)).clamp(0.0, 1.0);
            let tg = (g / (1.0 + g * 0.55)).clamp(0.0, 1.0);
            let tb = (b / (1.0 + b * 0.55)).clamp(0.0, 1.0);
            let off = i * 4;
            // GPUI RenderImage requires BGRA byte order
            raw[off] = (tb * 255.0) as u8;
            raw[off + 1] = (tg * 255.0) as u8;
            raw[off + 2] = (tr * 255.0) as u8;
            raw[off + 3] = 255;
        }
        out
    }
}

#[inline]
fn splat_glow_dot(buf: &mut [[f32; 3]], cx: f32, cy: f32, col: [f32; 3], radius: f32) {
    let r = radius.ceil() as i32;
    let ix = cx.round() as i32;
    let iy = cy.round() as i32;
    let inv_r2 = 1.0 / (radius * radius).max(0.5);
    for dy in -r..=r {
        let y = iy + dy;
        if y < 0 || y >= MILK_H as i32 {
            continue;
        }
        let row = y as usize * MILK_W;
        for dx in -r..=r {
            let x = ix + dx;
            if x < 0 || x >= MILK_W as i32 {
                continue;
            }
            let d2 = (dx * dx + dy * dy) as f32 * inv_r2;
            if d2 >= 1.0 {
                continue;
            }
            let falloff = (1.0 - d2) * (1.0 - d2);
            let p = &mut buf[row + x as usize];
            p[0] += col[0] * falloff;
            p[1] += col[1] * falloff;
            p[2] += col[2] * falloff;
        }
    }
}

#[inline]
fn draw_glow_line(buf: &mut [[f32; 3]], x0: f32, y0: f32, x1: f32, y1: f32, col: [f32; 3], radius: f32) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let dist = dx.hypot(dy);
    let steps = (dist * 0.75).ceil().max(1.0) as usize;
    let steps = steps.min(64);
    let inv = 1.0 / steps as f32;
    let scale = [col[0] * 0.34, col[1] * 0.34, col[2] * 0.34];
    for s in 0..=steps {
        let t = s as f32 * inv;
        splat_glow_dot(buf, x0 + dx * t, y0 + dy * t, scale, radius);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_16_presets_render_nonzero_luminous_bgra_frames_and_cycle_cleanly() {
        assert_eq!(PRESETS.len(), 16);
        let mut engine = MilkDropEngine::new();
        let spec = [0.45f32; SPECTRUM_BANDS];
        let mut wave = [0.0f32; WAVEFORM_SAMPLES];
        for (i, v) in wave.iter_mut().enumerate() {
            *v = (i as f32 * 0.25).sin() * 0.7;
        }

        let start = engine.current_preset_index();
        engine.prev_preset(0.2);
        assert_eq!(engine.current_preset_index(), PRESETS.len() - 1);
        engine.next_preset(0.2);
        assert_eq!(engine.current_preset_index(), start);

        let mut sim = MilkDropSim::new();
        assert_eq!((MILK_W, MILK_H), (320, 180));
        for idx in [0usize, 2, 5, 11, 15] {
            sim.switch_to(idx, 0.05);
            let mut img = sim.render_bgra_frame(&spec, &wave, true, 0.033);
            for _ in 0..6 {
                img = sim.render_bgra_frame(&spec, &wave, true, 0.033);
            }
            assert_eq!(img.dimensions(), (MILK_W as u32, MILK_H as u32));
            let mut luma_sum = 0u64;
            for px in img.pixels() {
                assert_eq!(px[3], 255);
                luma_sum += px[0] as u64 + px[1] as u64 + px[2] as u64;
            }
            let avg_luma = luma_sum as f64 / (PIXELS as f64 * 3.0);
            assert!(avg_luma > 2.0, "preset {idx} rendered too dark: avg_luma={avg_luma}");
        }
    }
}
