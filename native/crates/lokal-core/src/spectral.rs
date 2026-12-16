use anyhow::{Result, anyhow};
use rustfft::{FftPlanner, num_complex::Complex};
use std::f32::consts::PI;
use std::fs::File;
use std::path::Path;
use symphonia::core::audio::conv::IntoSample;
use symphonia::core::audio::{Audio, GenericAudioBufferRef};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

#[derive(Debug, Clone)]
pub struct SpectralReport {
    /// "ok" | "likely-lossy" | "lossy" | "inconclusive"
    pub verdict: String,
    pub cutoff_hz: Option<u32>,
    pub reason: String,
}

const FFT_LEN: usize = 4096;
const FLOOR_DB: f32 = -88.0;

/// Pure-Rust spectral cutoff analyzer (no ffmpeg required!).
/// Inspects high-frequency energy between 15 kHz and 21 kHz against the 1–8 kHz reference
/// across three sample windows in the track to spot upscaled/transcoded "fake FLAC" files.
pub fn analyze_file_spectrum(path: &Path) -> Result<SpectralReport> {
    if !path.exists() {
        return Err(anyhow!("file not found"));
    }
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| anyhow!("probe failed: {e}"))?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| anyhow!("no audio track"))?;
    let track_id = track.id;
    let codec_params = match track.codec_params.clone() {
        Some(CodecParameters::Audio(p)) => p,
        _ => return Err(anyhow!("missing audio codec parameters")),
    };
    let sr = codec_params.sample_rate.unwrap_or(0);
    if sr < 44_100 {
        return Ok(SpectralReport {
            verdict: "inconclusive".into(),
            cutoff_hz: None,
            reason: format!("Sample rate ({sr} Hz) too low to judge HF cutoff"),
        });
    }
    let duration_secs = track
        .num_frames
        .map(|n| n as f64 / sr as f64)
        .unwrap_or(0.0);

    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&codec_params, &AudioDecoderOptions::default())
        .map_err(|e| anyhow!("decoder failed: {e}"))?;

    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_LEN);
    let hann: Vec<f32> = (0..FFT_LEN)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_LEN as f32 - 1.0)).cos()))
        .collect();

    // Sample up to 3 positions across the track (25%, 50%, 75%) for representative HF energy
    let seek_points: Vec<f64> = if duration_secs >= 20.0 {
        vec![duration_secs * 0.25, duration_secs * 0.50, duration_secs * 0.75]
    } else {
        vec![0.0]
    };

    let mut peak_bins = vec![0.0f32; FFT_LEN / 2];
    let mut windows_analyzed = 0usize;

    for target_sec in seek_points {
        if target_sec > 0.5 {
            let seek_to = SeekTo::Time {
                time: Time::try_from_secs_f64(target_sec).unwrap_or(Time::ZERO),
                track_id: Some(track_id),
            };
            if format.seek(SeekMode::Coarse, seek_to).is_ok() {
                decoder.reset();
            }
        }

        let mut mono = Vec::with_capacity(FFT_LEN * 4);
        while mono.len() < FFT_LEN * 3 {
            let Ok(Some(pkt)) = format.next_packet() else {
                break;
            };
            if pkt.track_id != track_id {
                continue;
            }
            if let Ok(decoded) = decoder.decode(&pkt) {
                append_mono_f32(&decoded, &mut mono);
            }
        }

        for chunk in mono.chunks_exact(FFT_LEN) {
            let mut buf: Vec<Complex<f32>> = chunk
                .iter()
                .zip(hann.iter())
                .map(|(&s, &w)| Complex::new(s * w, 0.0))
                .collect();
            fft.process(&mut buf);
            for k in 0..(FFT_LEN / 2) {
                let mag = buf[k].norm() / (FFT_LEN as f32 * 0.5);
                if mag > peak_bins[k] {
                    peak_bins[k] = mag;
                }
            }
            windows_analyzed += 1;
        }
    }

    if windows_analyzed == 0 {
        return Ok(SpectralReport {
            verdict: "inconclusive".into(),
            cutoff_hz: None,
            reason: "Could not decode enough audio frames".into(),
        });
    }

    let bin_hz = sr as f32 / FFT_LEN as f32;
    let band_db = |lo_hz: f32, hi_hz: f32| -> f32 {
        let lo = ((lo_hz / bin_hz).floor() as usize).clamp(1, FFT_LEN / 2 - 1);
        let hi = ((hi_hz / bin_hz).ceil() as usize).clamp(lo + 1, FFT_LEN / 2);
        let mut sum = 0.0f32;
        for k in lo..hi {
            sum += peak_bins[k];
        }
        let avg = sum / (hi - lo) as f32;
        20.0 * (avg + 1e-9).log10()
    };

    let reference_db = band_db(1_000.0, 8_000.0);
    if reference_db < -70.0 {
        return Ok(SpectralReport {
            verdict: "inconclusive".into(),
            cutoff_hz: None,
            reason: "Too quiet to evaluate high-frequency content".into(),
        });
    }

    let bands: [(u32, f32, f32); 6] = [
        (15_000, 15_000.0, 16_000.0),
        (16_000, 16_000.0, 17_000.0),
        (17_000, 17_000.0, 18_000.0),
        (18_000, 18_000.0, 19_000.0),
        (19_000, 19_000.0, 20_000.0),
        (20_000, 20_000.0, 21_500.0),
    ];
    let levels: Vec<f32> = bands.iter().map(|&(_, lo, hi)| band_db(lo, hi)).collect();

    if levels.iter().all(|&l| l <= FLOOR_DB) {
        return Ok(SpectralReport {
            verdict: "lossy".into(),
            cutoff_hz: Some(15_000),
            reason: "Hard shelf below 15 kHz (typical low-bitrate lossy transcode)".into(),
        });
    }
    if levels[0] < reference_db - 46.0 {
        return Ok(SpectralReport {
            verdict: "inconclusive".into(),
            cutoff_hz: None,
            reason: "Recording naturally rolls off before 15 kHz".into(),
        });
    }

    // Detect sharp brick-wall drop (>18 dB cliff between adjacent 1 kHz bands into noise floor)
    let mut cutoff = None;
    for i in 0..(levels.len() - 1) {
        let drop = levels[i] - levels[i + 1];
        if drop >= 16.0 && levels[i + 1] <= FLOOR_DB + 6.0 {
            cutoff = Some(bands[i + 1].0);
            break;
        }
    }

    if let Some(hz) = cutoff {
        if hz <= 19_000 {
            return Ok(SpectralReport {
                verdict: "lossy".into(),
                cutoff_hz: Some(hz),
                reason: format!(
                    "Brick-wall cutoff near {:.1} kHz (likely transcoded MP3/AAC)",
                    hz as f32 / 1000.0
                ),
            });
        }
        return Ok(SpectralReport {
            verdict: "likely-lossy".into(),
            cutoff_hz: Some(hz),
            reason: format!(
                "Sharp roll-off near {:.1} kHz (similar to 256–320 kbps lossy)",
                hz as f32 / 1000.0
            ),
        });
    }

    Ok(SpectralReport {
        verdict: "ok".into(),
        cutoff_hz: None,
        reason: "Full high-frequency extension — consistent with true lossless".into(),
    })
}

fn append_mono_f32(buffer: &GenericAudioBufferRef<'_>, out: &mut Vec<f32>) {
    match buffer {
        GenericAudioBufferRef::F32(b) => {
            let p = b.plane(0).unwrap();
            out.extend_from_slice(&p[..b.frames()]);
        }
        GenericAudioBufferRef::S16(b) => {
            let p = b.plane(0).unwrap();
            out.extend(p[..b.frames()].iter().map(|&s| -> f32 { s.into_sample() }));
        }
        GenericAudioBufferRef::S24(b) => {
            let p = b.plane(0).unwrap();
            out.extend(p[..b.frames()].iter().map(|&s| -> f32 { s.into_sample() }));
        }
        GenericAudioBufferRef::S32(b) => {
            let p = b.plane(0).unwrap();
            out.extend(p[..b.frames()].iter().map(|&s| -> f32 { s.into_sample() }));
        }
        GenericAudioBufferRef::F64(b) => {
            let p = b.plane(0).unwrap();
            out.extend(p[..b.frames()].iter().map(|&s| s as f32));
        }
        _ => {}
    }
}
