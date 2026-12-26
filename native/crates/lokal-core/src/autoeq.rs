//! Embedded AutoEQ headphone catalog (466 profiles from `src/audio/autoeqCatalog.json`),
//! parametric RBJ biquad filter cascade, and live frequency response curve evaluator
//! (1:1 port of `src/audio/equalizerResponse.mjs`).

use serde::Deserialize;
use std::f64::consts::{PI, SQRT_2};
use std::sync::OnceLock;

const AUTOEQ_CATALOG_JSON: &str = include_str!("../../../../src/audio/autoeqCatalog.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterType {
    Peaking,
    LowShelf,
    HighShelf,
}

impl FilterType {
    fn from_code(code: &str) -> Self {
        match code {
            "LS" | "lowShelf" => Self::LowShelf,
            "HS" | "highShelf" => Self::HighShelf,
            _ => Self::Peaking,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ParametricBand {
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
    pub filter_type: FilterType,
}

#[derive(Debug, Clone)]
pub struct AutoEqProfile {
    pub id: String,
    pub brand: String,
    pub model: String,
    pub kind: String,
    pub source: String,
    pub preamp_db: f32,
    pub bands: Vec<ParametricBand>,
}

impl AutoEqProfile {
    pub fn display_name(&self) -> String {
        format!("{} {}", self.brand, self.model)
    }
}

#[derive(Deserialize)]
struct RawProfile {
    id: String,
    b: String,
    m: String,
    t: String,
    s: String,
    pa: f32,
    g: Vec<(f32, f32, f32, String)>,
}

static CATALOG: OnceLock<Vec<AutoEqProfile>> = OnceLock::new();

pub fn catalog() -> &'static [AutoEqProfile] {
    CATALOG.get_or_init(|| {
        let raw: Vec<RawProfile> = serde_json::from_str(AUTOEQ_CATALOG_JSON).unwrap_or_default();
        raw.into_iter()
            .map(|r| AutoEqProfile {
                id: r.id,
                brand: r.b,
                model: r.m,
                kind: r.t,
                source: r.s,
                preamp_db: r.pa,
                bands: r
                    .g
                    .into_iter()
                    .map(|(freq_hz, gain_db, q, code)| ParametricBand {
                        freq_hz,
                        gain_db,
                        q,
                        filter_type: FilterType::from_code(&code),
                    })
                    .collect(),
            })
            .collect()
    })
}

pub fn search_profiles(query: &str, limit: usize) -> Vec<&'static AutoEqProfile> {
    let q = query.trim().to_ascii_lowercase();
    let all = catalog();
    if q.is_empty() {
        return all.iter().take(limit).collect();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    all.iter()
        .filter(|p| {
            let hay = format!("{} {} {} {}", p.brand, p.model, p.kind, p.source).to_ascii_lowercase();
            tokens.iter().all(|tok| hay.contains(tok))
        })
        .take(limit)
        .collect()
}

pub fn find_profile(id: &str) -> Option<&'static AutoEqProfile> {
    catalog().iter().find(|p| p.id == id)
}

#[derive(Debug, Clone, Copy)]
pub struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a0: f64,
    pub a1: f64,
    pub a2: f64,
}

pub fn rbj_coeffs(band: ParametricBand, sample_rate: f64) -> BiquadCoeffs {
    let freq = (band.freq_hz as f64).clamp(20.0, sample_rate * 0.45);
    let omega = 2.0 * PI * freq / sample_rate;
    let cos_w = omega.cos();
    let sin_w = omega.sin();
    let a = 10.0_f64.powf(band.gain_db as f64 / 40.0);
    let alpha = sin_w / (2.0 * (band.q as f64).max(0.2));

    match band.filter_type {
        FilterType::LowShelf => {
            let p = 2.0 * a.sqrt() * (sin_w * (1.0 / SQRT_2));
            BiquadCoeffs {
                b0: a * ((a + 1.0) - (a - 1.0) * cos_w + p),
                b1: 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w),
                b2: a * ((a + 1.0) - (a - 1.0) * cos_w - p),
                a0: (a + 1.0) + (a - 1.0) * cos_w + p,
                a1: -2.0 * ((a - 1.0) + (a + 1.0) * cos_w),
                a2: (a + 1.0) + (a - 1.0) * cos_w - p,
            }
        }
        FilterType::HighShelf => {
            let p = 2.0 * a.sqrt() * (sin_w * (1.0 / SQRT_2));
            BiquadCoeffs {
                b0: a * ((a + 1.0) + (a - 1.0) * cos_w + p),
                b1: -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w),
                b2: a * ((a + 1.0) + (a - 1.0) * cos_w - p),
                a0: (a + 1.0) - (a - 1.0) * cos_w + p,
                a1: 2.0 * ((a - 1.0) - (a + 1.0) * cos_w),
                a2: (a + 1.0) - (a - 1.0) * cos_w - p,
            }
        }
        FilterType::Peaking => BiquadCoeffs {
            b0: 1.0 + alpha * a,
            b1: -2.0 * cos_w,
            b2: 1.0 - alpha * a,
            a0: 1.0 + alpha / a,
            a1: -2.0 * cos_w,
            a2: 1.0 - alpha / a,
        },
    }
}

pub fn response_db_at(coeffs: BiquadCoeffs, freq_hz: f64, sample_rate: f64) -> f64 {
    let w = 2.0 * PI * freq_hz / sample_rate;
    let c1 = w.cos();
    let s1 = w.sin();
    let c2 = (2.0 * w).cos();
    let s2 = (2.0 * w).sin();
    let num = (coeffs.b0 + coeffs.b1 * c1 + coeffs.b2 * c2)
        .hypot(coeffs.b1 * s1 + coeffs.b2 * s2);
    let den = (coeffs.a0 + coeffs.a1 * c1 + coeffs.a2 * c2)
        .hypot(coeffs.a1 * s1 + coeffs.a2 * s2);
    20.0 * (num.max(1e-12) / den.max(1e-12)).log10()
}

pub fn evaluate_curve_db(
    preamp_db: f32,
    bands: &[ParametricBand],
    freqs_hz: &[f64],
    sample_rate: f64,
) -> Vec<f32> {
    let stages: Vec<BiquadCoeffs> = bands.iter().map(|&b| rbj_coeffs(b, sample_rate)).collect();
    freqs_hz
        .iter()
        .map(|&hz| {
            let sum: f64 = stages.iter().map(|&c| response_db_at(c, hz, sample_rate)).sum();
            (preamp_db as f64 + sum) as f32
        })
        .collect()
}

/// Real-time stereo parametric EQ processor (for AutoEQ headphone correction).
pub struct ParametricEq {
    sample_rate: f64,
    preamp_lin: f32,
    stages: Vec<(BiquadCoeffs, [f64; 4])>, // (normalized coeffs, [x1L, x2L, y1L, y2L] / R interleaved via 2 arrays)
    states_l: Vec<[f64; 4]>,
    states_r: Vec<[f64; 4]>,
    active: bool,
}

impl ParametricEq {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000) as f64,
            preamp_lin: 1.0,
            stages: Vec::new(),
            states_l: Vec::new(),
            states_r: Vec::new(),
            active: false,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        self.sample_rate = sample_rate.max(8_000) as f64;
    }

    pub fn clear(&mut self) {
        self.active = false;
        self.stages.clear();
        self.states_l.clear();
        self.states_r.clear();
        self.preamp_lin = 1.0;
    }

    pub fn configure(&mut self, preamp_db: f32, bands: &[ParametricBand]) {
        self.preamp_lin = 10.0_f32.powf(preamp_db / 20.0);
        self.stages.clear();
        for &b in bands {
            if b.gain_db.abs() < 0.01 {
                continue;
            }
            let c = rbj_coeffs(b, self.sample_rate);
            let inv = 1.0 / c.a0;
            self.stages.push((
                BiquadCoeffs {
                    b0: c.b0 * inv,
                    b1: c.b1 * inv,
                    b2: c.b2 * inv,
                    a0: 1.0,
                    a1: c.a1 * inv,
                    a2: c.a2 * inv,
                },
                [0.0; 4],
            ));
        }
        self.states_l.resize(self.stages.len(), [0.0; 4]);
        self.states_r.resize(self.stages.len(), [0.0; 4]);
        self.active = !self.stages.is_empty() || (preamp_db.abs() > 0.05);
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        self.active
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.active {
            return (l, r);
        }
        let mut xl = l as f64 * self.preamp_lin as f64;
        let mut xr = r as f64 * self.preamp_lin as f64;
        for (i, (c, _)) in self.stages.iter().enumerate() {
            let sl = &mut self.states_l[i];
            let yl = c.b0 * xl + c.b1 * sl[0] + c.b2 * sl[1] - c.a1 * sl[2] - c.a2 * sl[3];
            sl[1] = sl[0];
            sl[0] = xl;
            sl[3] = sl[2];
            sl[2] = yl;
            xl = yl;

            let sr = &mut self.states_r[i];
            let yr = c.b0 * xr + c.b1 * sr[0] + c.b2 * sr[1] - c.a1 * sr[2] - c.a2 * sr[3];
            sr[1] = sr[0];
            sr[0] = xr;
            sr[3] = sr[2];
            sr[2] = yr;
            xr = yr;
        }
        (xl as f32, xr as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autoeq_catalog_loads_and_searches() {
        assert!(catalog().len() >= 400);
        let hits = search_profiles("64 audio", 10);
        assert!(!hits.is_empty());
        let first = hits[0];
        let curve = evaluate_curve_db(first.preamp_db, &first.bands, &[100.0, 1000.0, 10000.0], 48_000.0);
        assert_eq!(curve.len(), 3);
        assert!(curve.iter().all(|v| v.is_finite()));
    }
}
