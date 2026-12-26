//! Background Symphonia waveform peak extraction for Electron-style Waveform seekbar.

use anyhow::{Result, anyhow};
use std::fs::File;
use std::path::Path;
use symphonia::core::audio::{Audio, GenericAudioBufferRef};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub const DEFAULT_WAVEFORM_BARS: usize = 96;

/// Extracts normalized `0.0..=1.0` peak amplitudes across `bar_count` buckets.
/// Downsamples aggressively so a 4-minute FLAC completes in tens of milliseconds.
pub fn extract_waveform_peaks(path: &Path, bar_count: usize) -> Result<Vec<f32>> {
    let bars = bar_count.clamp(16, 256);
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut probed = symphonia::default::get_probe().probe(
        &hint,
        mss,
        FormatOptions::default(),
        MetadataOptions::default(),
    )?;
    let track = probed
        .default_track(TrackType::Audio)
        .ok_or_else(|| anyhow!("no audio track in {}", path.display()))?;
    let track_id = track.id;
    let codec_params = match track.codec_params.clone() {
        Some(CodecParameters::Audio(p)) => p,
        _ => return Err(anyhow!("missing audio codec params")),
    };
    let total_frames = track.num_frames.unwrap_or(0);
    let mut decoder =
        symphonia::default::get_codecs().make_audio_decoder(&codec_params, &AudioDecoderOptions::default())?;

    let mut peaks = vec![0.0f32; bars];
    let mut raw_samples: Vec<f32> = Vec::with_capacity(if total_frames > 0 { 0 } else { 4096 });
    let frames_per_bar = if total_frames > 0 {
        (total_frames / bars as u64).max(1)
    } else {
        0
    };
    let mut frame_cursor: u64 = 0;

    // For unknown-length streams, keep a coarse per-packet peak summary.
    while let Ok(Some(packet)) = probed.next_packet() {
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let n_frames = decoded.frames() as u64;
        if n_frames == 0 {
            continue;
        }
        // Sample up to 64 evenly spaced frames per packet for speed.
        let stride = (n_frames as usize / 64).max(1);
        let mut pkt_peak = 0.0f32;
        let sample_at = |buf: &GenericAudioBufferRef<'_>, idx: usize| -> f32 {
            match buf {
                GenericAudioBufferRef::F32(b) => b.plane(0).map(|p| p[idx].abs()).unwrap_or(0.0),
                GenericAudioBufferRef::S16(b) => b.plane(0).map(|p| p[idx].unsigned_abs() as f32 / 32768.0).unwrap_or(0.0),
                GenericAudioBufferRef::S24(b) => b.plane(0).map(|p| (p[idx].inner().unsigned_abs() as f32) / 8_388_608.0).unwrap_or(0.0),
                GenericAudioBufferRef::S32(b) => b.plane(0).map(|p| (p[idx].unsigned_abs() as f32) / 2_147_483_648.0).unwrap_or(0.0),
                GenericAudioBufferRef::F64(b) => b.plane(0).map(|p| p[idx].abs() as f32).unwrap_or(0.0),
                GenericAudioBufferRef::U8(b) => b.plane(0).map(|p| ((p[idx] as f32) - 128.0).abs() / 128.0).unwrap_or(0.0),
                _ => 0.0,
            }
        };

        if frames_per_bar > 0 {
            let mut i = 0usize;
            while i < n_frames as usize {
                let abs = sample_at(&decoded, i);
                let bin = ((frame_cursor + i as u64) / frames_per_bar).min(bars as u64 - 1) as usize;
                if abs > peaks[bin] {
                    peaks[bin] = abs;
                }
                i += stride;
            }
        } else {
            let mut i = 0usize;
            while i < n_frames as usize {
                let abs = sample_at(&decoded, i);
                if abs > pkt_peak {
                    pkt_peak = abs;
                }
                i += stride;
            }
            raw_samples.push(pkt_peak);
        }
        frame_cursor += n_frames;
    }

    if frames_per_bar == 0 && !raw_samples.is_empty() {
        let len = raw_samples.len();
        for (bin, slot) in peaks.iter_mut().enumerate() {
            let start = bin * len / bars;
            let end = ((bin + 1) * len / bars).max(start + 1).min(len);
            let mut m = 0.0f32;
            for &v in &raw_samples[start..end] {
                if v > m {
                    m = v;
                }
            }
            *slot = m;
        }
    }

    let max_peak = peaks.iter().copied().fold(0.0f32, f32::max);
    if max_peak > 1e-4 {
        for v in &mut peaks {
            // Slight gamma compression makes quiet passages readable while preserving dynamics.
            *v = (*v / max_peak).powf(0.82).clamp(0.06, 1.0);
        }
    } else {
        for v in &mut peaks {
            *v = 0.12;
        }
    }
    Ok(peaks)
}
