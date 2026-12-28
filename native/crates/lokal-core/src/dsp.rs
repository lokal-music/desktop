use rustfft::{FftPlanner, num_complex::Complex};
use std::f32::consts::PI;

pub const EQ_FREQUENCIES: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

pub const EQ_LABELS: [&str; 10] = [
    "31", "62", "125", "250", "500", "1K", "2K", "4K", "8K", "16K",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqPreset {
    Flat,
    BassBoost,
    Vocal,
    Warm,
    VShape,
    Studio,
}

impl EqPreset {
    pub const ALL: [Self; 6] = [
        Self::Flat,
        Self::BassBoost,
        Self::Vocal,
        Self::Warm,
        Self::VShape,
        Self::Studio,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::BassBoost => "Bass",
            Self::Vocal => "Vocal",
            Self::Warm => "Warm",
            Self::VShape => "V-Shape",
            Self::Studio => "Studio",
        }
    }

    pub fn gains_db(self) -> [f32; 10] {
        match self {
            Self::Flat => [0.0; 10],
            Self::BassBoost => [6.0, 5.0, 3.5, 1.5, 0.0, 0.0, 0.5, 1.0, 1.5, 1.0],
            Self::Vocal => [-2.0, -1.5, 0.0, 1.5, 3.5, 4.0, 3.0, 1.5, 0.0, -1.0],
            Self::Warm => [3.5, 2.5, 2.0, 1.0, 0.5, 0.0, -0.5, -1.0, -1.5, -2.0],
            Self::VShape => [5.0, 4.0, 2.0, -1.0, -2.0, -1.5, 1.0, 3.0, 4.5, 5.0],
            Self::Studio => [1.0, 0.5, 0.0, -0.5, 0.0, 0.5, 1.0, 1.5, 1.0, 0.5],
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct BiquadCoeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl BiquadCoeffs {
    fn peaking(sample_rate: f32, freq: f32, q: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.01 || freq >= sample_rate * 0.48 {
            return Self {
                b0: 1.0,
                b1: 0.0,
                b2: 0.0,
                a1: 0.0,
                a2: 0.0,
            };
        }
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct BiquadState {
    z1: f32,
    z2: f32,
}

impl BiquadState {
    #[inline]
    fn process(&mut self, x: f32, c: &BiquadCoeffs) -> f32 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        y
    }
}

pub struct TenBandEq {
    sample_rate: f32,
    enabled: bool,
    gains_db: [f32; 10],
    coeffs: [BiquadCoeffs; 10],
    states: [[BiquadState; 10]; 2],
}

/// Gentle C1-continuous `tanh` soft-clip limiter for Volume Booster (>100%) and heavy EQ boosts.
/// Transparent (`y == x`) for `|x| <= 0.85`, smoothly saturating asymptotically toward `±0.999`.
#[inline]
pub fn soft_limit_sample(x: f32) -> f32 {
    const KNEE: f32 = 0.85;
    const CEIL: f32 = 0.999;
    const HEADROOM: f32 = CEIL - KNEE;
    let abs = x.abs();
    if abs <= KNEE {
        x
    } else {
        x.signum() * (KNEE + HEADROOM * ((abs - KNEE) / HEADROOM).tanh())
    }
}

impl TenBandEq {
    pub fn new(sample_rate: u32) -> Self {
        let mut eq = Self {
            sample_rate: sample_rate.max(8000) as f32,
            enabled: false,
            gains_db: [0.0; 10],
            coeffs: [BiquadCoeffs::peaking(48000.0, 1000.0, 1.4, 0.0); 10],
            states: [[BiquadState::default(); 10]; 2],
        };
        eq.recompute();
        eq
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sr = sample_rate.max(8000) as f32;
        if (sr - self.sample_rate).abs() > 1.0 {
            self.sample_rate = sr;
            self.states = [[BiquadState::default(); 10]; 2];
            self.recompute();
        }
    }

    pub fn configure(&mut self, enabled: bool, gains_db: [f32; 10]) {
        self.enabled = enabled;
        self.gains_db = gains_db;
        self.recompute();
    }

    pub fn is_active(&self) -> bool {
        self.enabled && self.gains_db.iter().any(|g| g.abs() >= 0.05)
    }

    fn recompute(&mut self) {
        for i in 0..10 {
            self.coeffs[i] =
                BiquadCoeffs::peaking(self.sample_rate, EQ_FREQUENCIES[i], 1.41, self.gains_db[i]);
        }
    }

    #[inline]
    pub fn process_stereo(&mut self, left: f32, right: f32) -> (f32, f32) {
        if !self.is_active() {
            return (left, right);
        }
        let mut l = left;
        let mut r = right;
        for band in 0..10 {
            if self.gains_db[band].abs() >= 0.05 {
                let c = &self.coeffs[band];
                l = self.states[0][band].process(l, c);
                r = self.states[1][band].process(r, c);
            }
        }
        (soft_limit_sample(l), soft_limit_sample(r))
    }
}

pub const SPECTRUM_BANDS: usize = 32;
pub const WAVEFORM_SAMPLES: usize = 128;
pub const BUTTERCHURN_WAVEFORM_SAMPLES: usize = 1024;
const FFT_SIZE: usize = 512;

/// Lock-free-friendly real-time 32-band logarithmic FFT spectrum analyzer.
pub struct SpectrumAnalyzer {
    fft: std::sync::Arc<dyn rustfft::Fft<f32>>,
    window: [f32; FFT_SIZE],
    ring: [f32; FFT_SIZE],
    cursor: usize,
    bc_ring: [u8; BUTTERCHURN_WAVEFORM_SAMPLES],
    bc_cursor: usize,
    smoothed: [f32; SPECTRUM_BANDS],
}

impl SpectrumAnalyzer {
    pub fn new() -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let mut window = [0.0f32; FFT_SIZE];
        for (i, w) in window.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE as f32 - 1.0)).cos());
        }
        Self {
            fft,
            window,
            ring: [0.0; FFT_SIZE],
            cursor: 0,
            bc_ring: [128; BUTTERCHURN_WAVEFORM_SAMPLES],
            bc_cursor: 0,
            smoothed: [0.0; SPECTRUM_BANDS],
        }
    }

    pub fn push_mono(&mut self, sample: f32) {
        self.ring[self.cursor] = sample;
        self.cursor = (self.cursor + 1) % FFT_SIZE;
        self.bc_ring[self.bc_cursor] = (sample.clamp(-1.0, 1.0) * 127.0 + 128.0).clamp(0.0, 255.0) as u8;
        self.bc_cursor = (self.bc_cursor + 1) % BUTTERCHURN_WAVEFORM_SAMPLES;
    }

    pub fn compute_bands(&mut self) -> [f32; SPECTRUM_BANDS] {
        let mut buf = [Complex::new(0.0f32, 0.0f32); FFT_SIZE];
        for i in 0..FFT_SIZE {
            let idx = (self.cursor + i) % FFT_SIZE;
            buf[i].re = self.ring[idx] * self.window[i];
        }
        self.fft.process(&mut buf);

        let nyquist_bins = FFT_SIZE / 2;
        let min_bin = 1.0f32;
        let max_bin = (nyquist_bins - 1) as f32;

        for b in 0..SPECTRUM_BANDS {
            let t0 = b as f32 / SPECTRUM_BANDS as f32;
            let t1 = (b + 1) as f32 / SPECTRUM_BANDS as f32;
            let lo = (min_bin * (max_bin / min_bin).powf(t0)).floor() as usize;
            let hi = ((min_bin * (max_bin / min_bin).powf(t1)).ceil() as usize)
                .max(lo + 1)
                .min(nyquist_bins);

            let mut sum = 0.0f32;
            for k in lo..hi {
                let mag = buf[k].norm() / (FFT_SIZE as f32 * 0.25);
                sum += mag;
            }
            let avg = sum / (hi - lo) as f32;
            // Convert magnitude to perceptually pleasing 0..1 bar height
            let db = 20.0 * (avg + 1e-6).log10();
            let norm = ((db + 54.0) / 50.0).clamp(0.0, 1.0);
            let prev = self.smoothed[b];
            self.smoothed[b] = if norm > prev {
                prev * 0.35 + norm * 0.65
            } else {
                prev * 0.80 + norm * 0.20
            };
        }

        self.smoothed
    }

    pub fn decay(&mut self) -> [f32; SPECTRUM_BANDS] {
        for v in &mut self.smoothed {
            *v *= 0.84;
            if *v < 0.004 {
                *v = 0.0;
            }
        }
        self.smoothed
    }

    /// Returns the most recent `WAVEFORM_SAMPLES` mono time-domain samples ending at `self.cursor`.
    pub fn waveform_snapshot(&self) -> [f32; WAVEFORM_SAMPLES] {
        let mut out = [0.0f32; WAVEFORM_SAMPLES];
        let step = FFT_SIZE / WAVEFORM_SAMPLES;
        for (i, slot) in out.iter_mut().enumerate() {
            let offset = (self.cursor + i * step) % FFT_SIZE;
            *slot = self.ring[offset].clamp(-1.0, 1.0);
        }
        out
    }

    /// Returns the most recent 1024 unsigned 8-bit PCM samples (`128` = silence) for Butterchurn.
    pub fn waveform_1024_u8(&self) -> [u8; BUTTERCHURN_WAVEFORM_SAMPLES] {
        let mut out = [128u8; BUTTERCHURN_WAVEFORM_SAMPLES];
        let tail = BUTTERCHURN_WAVEFORM_SAMPLES - self.bc_cursor;
        out[..tail].copy_from_slice(&self.bc_ring[self.bc_cursor..]);
        if self.bc_cursor > 0 {
            out[tail..].copy_from_slice(&self.bc_ring[..self.bc_cursor]);
        }
        out
    }
}

impl Default for SpectrumAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}
