use crate::autoeq::{ParametricEq, find_profile};
use crate::dsp::{
    BUTTERCHURN_WAVEFORM_SAMPLES, SPECTRUM_BANDS, SpectrumAnalyzer, TenBandEq, WAVEFORM_SAMPLES,
    soft_limit_sample,
};
use crate::model::{AudioPipelineInfo, PlaybackStatus};
use anyhow::{Context, Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use ringbuf::HeapRb;
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use symphonia::core::audio::conv::IntoSample;
use symphonia::core::audio::{Audio, GenericAudioBufferRef};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

const RING_CAPACITY_SAMPLES: usize = 48_000 * 2 * 3; // ~3s stereo @ 48kHz

#[derive(Debug, Clone)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone)]
pub struct EqSettings {
    pub enabled: bool,
    pub gains_db: [f32; 10],
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            gains_db: [0.0; 10],
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioSnapshot {
    pub status: PlaybackStatus,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub volume: f32,
    pub speed: f32,
    pub muted: bool,
    pub is_live_stream: bool,
    pub track_ended: bool,
    pub spectrum: [f32; SPECTRUM_BANDS],
    pub waveform: [f32; WAVEFORM_SAMPLES],
    pub pipeline: AudioPipelineInfo,
    pub last_error: Option<String>,
}

struct SharedPlaybackState {
    is_playing: AtomicBool,
    muted: AtomicBool,
    is_live_stream: AtomicBool,
    volume_bits: AtomicU32,
    speed_bits: AtomicU32,
    replaygain_lin_bits: AtomicU32,
    fade_secs_bits: AtomicU32,
    samples_played: AtomicU64,
    sample_rate: AtomicU32,
    duration_millis: AtomicU64,
    eof_decoded: AtomicBool,
    track_ended: AtomicBool,
    flush_ring: AtomicBool,
    eq_dirty: AtomicBool,
    eq_settings: Mutex<EqSettings>,
    autoeq_profile_id: Mutex<Option<String>>,
    spectrum: Mutex<[f32; SPECTRUM_BANDS]>,
    waveform: Mutex<[f32; WAVEFORM_SAMPLES]>,
    bc_waveform: Mutex<[u8; BUTTERCHURN_WAVEFORM_SAMPLES]>,
    pipeline: Mutex<AudioPipelineInfo>,
    last_error: Mutex<Option<String>>,
}

impl SharedPlaybackState {
    fn new() -> Self {
        Self {
            is_playing: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            is_live_stream: AtomicBool::new(false),
            volume_bits: AtomicU32::new(0.85f32.to_bits()),
            speed_bits: AtomicU32::new(1.0f32.to_bits()),
            replaygain_lin_bits: AtomicU32::new(1.0f32.to_bits()),
            fade_secs_bits: AtomicU32::new(0.0f32.to_bits()),
            samples_played: AtomicU64::new(0),
            sample_rate: AtomicU32::new(48_000),
            duration_millis: AtomicU64::new(0),
            eof_decoded: AtomicBool::new(false),
            track_ended: AtomicBool::new(false),
            flush_ring: AtomicBool::new(false),
            eq_dirty: AtomicBool::new(false),
            eq_settings: Mutex::new(EqSettings::default()),
            autoeq_profile_id: Mutex::new(None),
            spectrum: Mutex::new([0.0; SPECTRUM_BANDS]),
            waveform: Mutex::new([0.0; WAVEFORM_SAMPLES]),
            bc_waveform: Mutex::new([128; BUTTERCHURN_WAVEFORM_SAMPLES]),
            pipeline: Mutex::new(AudioPipelineInfo::default()),
            last_error: Mutex::new(None),
        }
    }

    fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed)).clamp(0.0, 1.5)
    }

    fn speed(&self) -> f32 {
        f32::from_bits(self.speed_bits.load(Ordering::Relaxed)).clamp(0.5, 2.0)
    }

    fn replaygain_linear(&self) -> f32 {
        f32::from_bits(self.replaygain_lin_bits.load(Ordering::Relaxed)).clamp(0.1, 3.0)
    }

    fn fade_secs(&self) -> f32 {
        f32::from_bits(self.fade_secs_bits.load(Ordering::Relaxed)).clamp(0.0, 12.0)
    }
}

struct DecoderControl {
    stop: AtomicBool,
    seek_millis: AtomicU64,
}

const NO_SEEK: u64 = u64::MAX;

/// Streaming non-seekable HTTP adapter for live Internet Radio playback through Symphonia.
struct HttpStreamSource {
    reader: Box<dyn Read + Send + Sync>,
}

impl Read for HttpStreamSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buf)
    }
}

impl Seek for HttpStreamSource {
    fn seek(&mut self, _pos: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "live HTTP radio stream is not seekable",
        ))
    }
}

impl MediaSource for HttpStreamSource {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

pub struct AudioEngine {
    shared: Arc<SharedPlaybackState>,
    selected_device: Option<String>,
    _stream: Option<cpal::Stream>,
    decoder_ctrl: Option<Arc<DecoderControl>>,
    decoder_thread: Option<JoinHandle<()>>,
    current_source: Option<String>,
}

impl AudioEngine {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(SharedPlaybackState::new()),
            selected_device: None,
            _stream: None,
            decoder_ctrl: None,
            decoder_thread: None,
            current_source: None,
        }
    }

    pub fn list_output_devices() -> Vec<AudioDeviceInfo> {
        let host = cpal::default_host();
        let default_name = host
            .default_output_device()
            .and_then(|d| d.description().ok())
            .map(|d| d.name().to_string())
            .unwrap_or_default();
        let mut out = Vec::new();
        if let Ok(devices) = host.output_devices() {
            for dev in devices {
                if let Ok(desc) = dev.description() {
                    let name = desc.name().to_string();
                    let is_default = name == default_name;
                    out.push(AudioDeviceInfo { name, is_default });
                }
            }
        }
        if out.is_empty() {
            out.push(AudioDeviceInfo {
                name: "System Default".to_string(),
                is_default: true,
            });
        }
        out
    }

    pub fn set_output_device(&mut self, device_name: Option<String>) -> Result<()> {
        self.selected_device = device_name;
        if let Some(src) = self.current_source.clone() {
            let pos = self.position_secs();
            let was_playing = self.shared.is_playing.load(Ordering::Acquire);
            if src.starts_with("http://") || src.starts_with("https://") {
                self.load_and_play_url(&src, None)?;
            } else {
                self.load_and_play(&src, pos)?;
            }
            if !was_playing {
                self.pause();
            }
        }
        Ok(())
    }

    pub fn selected_device(&self) -> Option<&str> {
        self.selected_device.as_deref()
    }

    pub fn stop(&mut self) {
        self.shared.is_playing.store(false, Ordering::Release);
        if let Some(ctrl) = self.decoder_ctrl.take() {
            ctrl.stop.store(true, Ordering::Release);
        }
        if let Some(handle) = self.decoder_thread.take() {
            let _ = handle.join();
        }
        self._stream = None;
        self.shared.samples_played.store(0, Ordering::Release);
        self.shared.eof_decoded.store(false, Ordering::Release);
        self.shared.track_ended.store(false, Ordering::Release);
        self.shared.is_live_stream.store(false, Ordering::Release);
        *self.shared.spectrum.lock() = [0.0; SPECTRUM_BANDS];
        *self.shared.waveform.lock() = [0.0; WAVEFORM_SAMPLES];
    }

    /// Play a live Internet Radio HTTP stream natively through Symphonia + EQ + FFT + CPAL.
    pub fn load_and_play_url(&mut self, url: &str, codec_hint: Option<&str>) -> Result<()> {
        self.stop();
        *self.shared.last_error.lock() = None;
        self.current_source = Some(url.to_string());

        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(6)))
            .build()
            .new_agent();
        let resp = agent
            .get(url)
            .header("User-Agent", "Lokal-Rust/2.0")
            .call()
            .map_err(|e| anyhow!("radio stream connect failed: {e}"))?;

        let content_type = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();

        let reader: Box<dyn Read + Send + Sync> = Box::new(resp.into_body().into_reader());
        let source = HttpStreamSource { reader };
        let mss = MediaSourceStream::new(Box::new(source), Default::default());

        let mut hint = Hint::new();
        if !content_type.is_empty() {
            let mime = content_type.split(';').next().unwrap_or("").trim();
            if !mime.is_empty() {
                hint.mime_type(mime);
            }
        }
        if let Some(c) = codec_hint {
            let lc = c.to_ascii_lowercase();
            if lc.contains("mp3") {
                hint.with_extension("mp3");
            } else if lc.contains("aac") {
                hint.with_extension("aac");
            } else if lc.contains("ogg") || lc.contains("vorbis") {
                hint.with_extension("ogg");
            } else if lc.contains("flac") {
                hint.with_extension("flac");
            }
        }

        let format = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
            .map_err(|e| anyhow!("could not decode radio stream ({content_type}): {e}"))?;

        self.start_format_pipeline(
            format,
            codec_hint.unwrap_or("LIVE STREAM").to_uppercase(),
            url.to_string(),
            0.0,
            true,
        )
    }

    pub fn load_and_play(&mut self, file_path: &str, start_secs: f64) -> Result<()> {
        self.stop();
        *self.shared.last_error.lock() = None;
        self.current_source = Some(file_path.to_string());

        let path = Path::new(file_path);
        if !path.exists() {
            let msg = format!("Audio file not found: {file_path}");
            *self.shared.last_error.lock() = Some(msg.clone());
            return Err(anyhow!(msg));
        }

        let file = File::open(path).with_context(|| format!("open {file_path}"))?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let format = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
            .map_err(|e| anyhow!("unsupported or unreadable audio file: {e}"))?;

        let codec_name = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("PCM")
            .to_uppercase();

        self.start_format_pipeline(format, codec_name, file_path.to_string(), start_secs, false)
    }

    fn start_format_pipeline(
        &mut self,
        mut format: Box<dyn symphonia::core::formats::FormatReader>,
        codec_name: String,
        source_label: String,
        start_secs: f64,
        is_live: bool,
    ) -> Result<()> {
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| anyhow!("no audio track found in {source_label}"))?;
        let track_id = track.id;
        let codec_params = match track.codec_params.clone() {
            Some(CodecParameters::Audio(p)) => p,
            _ => return Err(anyhow!("track has no audio codec parameters in {source_label}")),
        };
        let source_sr = codec_params.sample_rate.unwrap_or(44_100);
        let source_ch = codec_params
            .channels
            .as_ref()
            .map(|c| c.count() as u16)
            .unwrap_or(2)
            .max(1);
        let source_bits = codec_params.bits_per_sample;
        let duration_secs = if is_live {
            0.0
        } else {
            track
                .num_frames
                .map(|n| n as f64 / source_sr as f64)
                .unwrap_or(0.0)
        };

        let host = cpal::default_host();
        let device = self
            .selected_device
            .as_deref()
            .and_then(|wanted| {
                host.output_devices()
                    .ok()?
                    .find(|d| d.description().ok().map(|desc| desc.name() == wanted).unwrap_or(false))
            })
            .or_else(|| host.default_output_device())
            .ok_or_else(|| anyhow!("no audio output device available"))?;

        let device_name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| "System Default".into());
        let chosen_config = choose_output_config(&device, source_sr)?;
        let out_sr = chosen_config.sample_rate;
        let out_ch = chosen_config.channels.max(1);

        let rb = HeapRb::<f32>::new(RING_CAPACITY_SAMPLES);
        let (mut prod, mut cons) = rb.split();

        self.shared.sample_rate.store(out_sr, Ordering::Release);
        self.shared
            .duration_millis
            .store((duration_secs * 1000.0) as u64, Ordering::Release);
        self.shared.samples_played.store(
            (start_secs.max(0.0) * out_sr as f64) as u64,
            Ordering::Release,
        );
        self.shared.eof_decoded.store(false, Ordering::Release);
        self.shared.track_ended.store(false, Ordering::Release);
        self.shared.is_live_stream.store(is_live, Ordering::Release);
        self.shared.is_playing.store(true, Ordering::Release);

        {
            let eq = self.shared.eq_settings.lock();
            let vol = self.shared.volume();
            let speed = self.shared.speed();
            *self.shared.pipeline.lock() = AudioPipelineInfo {
                device_name: device_name.clone(),
                source_codec: codec_name,
                source_sample_rate: source_sr,
                source_bit_depth: source_bits,
                source_channels: source_ch,
                output_sample_rate: out_sr,
                output_channels: out_ch,
                resampled: source_sr != out_sr || (speed - 1.0).abs() > 0.01,
                eq_active: eq.enabled && eq.gains_db.iter().any(|g| g.abs() >= 0.05),
                volume_attenuated: (vol - 1.0).abs() > 0.01,
                buffer_fill_pct: 0,
            };
        }

        let ctrl = Arc::new(DecoderControl {
            stop: AtomicBool::new(false),
            seek_millis: AtomicU64::new(if !is_live && start_secs > 0.05 {
                (start_secs * 1000.0) as u64
            } else {
                NO_SEEK
            }),
        });
        let ctrl_thread = Arc::clone(&ctrl);
        let shared_dec = Arc::clone(&self.shared);

        let handle = thread::Builder::new()
            .name("lokal-decoder".to_string())
            .spawn(move || {
                let mut decoder = match symphonia::default::get_codecs()
                    .make_audio_decoder(&codec_params, &AudioDecoderOptions::default())
                {
                    Ok(d) => d,
                    Err(e) => {
                        *shared_dec.last_error.lock() =
                            Some(format!("decoder init failed for {source_label}: {e}"));
                        shared_dec.eof_decoded.store(true, Ordering::Release);
                        return;
                    }
                };

                let mut interleaved = Vec::<f32>::with_capacity(8192);
                let mut stereo_buf = Vec::<f32>::with_capacity(8192);
                let mut resampled_buf = Vec::<f32>::with_capacity(12288);
                let mut resample_frac = 0.0f64;
                let mut prev_l = 0.0f32;
                let mut prev_r = 0.0f32;

                loop {
                    if ctrl_thread.stop.load(Ordering::Acquire) {
                        break;
                    }

                    if !is_live {
                        let pending_seek = ctrl_thread.seek_millis.swap(NO_SEEK, Ordering::AcqRel);
                        if pending_seek != NO_SEEK {
                            let secs = pending_seek as f64 / 1000.0;
                            let seek_to = SeekTo::Time {
                                time: Time::try_from_secs_f64(secs).unwrap_or(Time::ZERO),
                                track_id: Some(track_id),
                            };
                            if format.seek(SeekMode::Coarse, seek_to).is_ok() {
                                decoder.reset();
                                shared_dec.samples_played.store(
                                    (secs * out_sr as f64) as u64,
                                    Ordering::Release,
                                );
                                shared_dec.eof_decoded.store(false, Ordering::Release);
                                shared_dec.track_ended.store(false, Ordering::Release);
                                shared_dec.flush_ring.store(true, Ordering::Release);
                            }
                        }
                    }

                    if prod.vacant_len() < 8192 {
                        thread::sleep(Duration::from_millis(8));
                        continue;
                    }

                    let packet = match format.next_packet() {
                        Ok(Some(pkt)) => pkt,
                        Ok(None) => {
                            shared_dec.eof_decoded.store(true, Ordering::Release);
                            while !ctrl_thread.stop.load(Ordering::Acquire)
                                && ctrl_thread.seek_millis.load(Ordering::Acquire) == NO_SEEK
                            {
                                thread::sleep(Duration::from_millis(20));
                            }
                            continue;
                        }
                        Err(_) => {
                            shared_dec.eof_decoded.store(true, Ordering::Release);
                            break;
                        }
                    };

                    if packet.track_id != track_id {
                        continue;
                    }

                    let decoded = match decoder.decode(&packet) {
                        Ok(buf) => buf,
                        Err(_) => continue,
                    };

                    let spec_ch = decoded.spec().channels().count().max(1);
                    let spec_sr = decoded.spec().rate();
                    interleaved.clear();
                    convert_to_interleaved_f32(&decoded, &mut interleaved);

                    stereo_buf.clear();
                    let frames = interleaved.len() / spec_ch;
                    stereo_buf.reserve(frames * 2);
                    for f in 0..frames {
                        let l = interleaved[f * spec_ch];
                        let r = if spec_ch >= 2 {
                            interleaved[f * spec_ch + 1]
                        } else {
                            l
                        };
                        stereo_buf.push(l);
                        stereo_buf.push(r);
                    }

                    let speed = if is_live { 1.0 } else { shared_dec.speed() as f64 };
                    let needs_resample =
                        (spec_sr != out_sr || (speed - 1.0).abs() > 0.005) && spec_sr > 0;

                    let to_push: &[f32] = if needs_resample {
                        resampled_buf.clear();
                        let ratio = (spec_sr as f64 * speed) / out_sr as f64;
                        let in_frames = stereo_buf.len() / 2;
                        let mut pos = resample_frac;
                        while (pos as usize) < in_frames {
                            let idx = pos as usize;
                            let frac = (pos - idx as f64) as f32;
                            let (l0, r0) = if idx == 0 {
                                (prev_l, prev_r)
                            } else {
                                (stereo_buf[(idx - 1) * 2], stereo_buf[(idx - 1) * 2 + 1])
                            };
                            let l1 = stereo_buf[idx * 2];
                            let r1 = stereo_buf[idx * 2 + 1];
                            resampled_buf.push(l0 + (l1 - l0) * frac);
                            resampled_buf.push(r0 + (r1 - r0) * frac);
                            pos += ratio;
                        }
                        if in_frames > 0 {
                            prev_l = stereo_buf[(in_frames - 1) * 2];
                            prev_r = stereo_buf[(in_frames - 1) * 2 + 1];
                        }
                        resample_frac = pos - in_frames as f64;
                        &resampled_buf
                    } else {
                        &stereo_buf
                    };

                    let mut offset = 0;
                    while offset < to_push.len() {
                        if ctrl_thread.stop.load(Ordering::Acquire)
                            || (!is_live && ctrl_thread.seek_millis.load(Ordering::Acquire) != NO_SEEK)
                        {
                            break;
                        }
                        let pushed = prod.push_slice(&to_push[offset..]);
                        offset += pushed;
                        if offset < to_push.len() {
                            thread::sleep(Duration::from_millis(4));
                        }
                    }
                }
            })?;

        let shared_cb = Arc::clone(&self.shared);
        let mut eq = TenBandEq::new(out_sr);
        let mut parametric_eq = ParametricEq::new(out_sr);
        {
            let cfg = shared_cb.eq_settings.lock();
            eq.configure(cfg.enabled, cfg.gains_db);
        }
        {
            let pid = shared_cb.autoeq_profile_id.lock().clone();
            if let Some(ref id) = pid {
                if let Some(prof) = find_profile(id) {
                    parametric_eq.configure(prof.preamp_db, &prof.bands);
                }
            }
        }
        let mut analyzer = SpectrumAnalyzer::new();
        let mut frames_since_fft = 0usize;
        let channels = out_ch as usize;

        let stream = device
            .build_output_stream(
                chosen_config,
                move |data: &mut [f32], _| {
                    if shared_cb.eq_dirty.swap(false, Ordering::AcqRel) {
                        let cfg = shared_cb.eq_settings.lock();
                        eq.configure(cfg.enabled, cfg.gains_db);
                        let pid = shared_cb.autoeq_profile_id.lock().clone();
                        match pid.as_deref().and_then(find_profile) {
                            Some(prof) => parametric_eq.configure(prof.preamp_db, &prof.bands),
                            None => parametric_eq.clear(),
                        }
                    }

                    if shared_cb.flush_ring.swap(false, Ordering::AcqRel) {
                        let avail = cons.occupied_len();
                        if avail > 0 {
                            cons.skip(avail);
                        }
                    }

                    let playing = shared_cb.is_playing.load(Ordering::Acquire);
                    let muted = shared_cb.muted.load(Ordering::Acquire);
                    let base_gain = if muted {
                        0.0
                    } else {
                        shared_cb.volume() * shared_cb.replaygain_linear()
                    };

                    let frames = data.len() / channels;
                    let mut frames_consumed = 0u64;

                    if !playing {
                        data.fill(0.0);
                        let decayed = analyzer.decay();
                        if let Some(mut guard) = shared_cb.spectrum.try_lock() {
                            *guard = decayed;
                        }
                        if let Some(mut wg) = shared_cb.waveform.try_lock() {
                            for v in wg.iter_mut() {
                                *v *= 0.72;
                            }
                        }
                        return;
                    }

                    let fade_s = shared_cb.fade_secs() as f64;
                    let dur_s = shared_cb.duration_millis.load(Ordering::Relaxed) as f64 / 1000.0;
                    let played_start = shared_cb.samples_played.load(Ordering::Relaxed);
                    let sr_f = out_sr.max(1) as f64;

                    let mut scratch = [0.0f32; 2];
                    for f in 0..frames {
                        let got = cons.pop_slice(&mut scratch);
                        let (l, r) = if got == 2 {
                            frames_consumed += 1;
                            let mut env = 1.0f32;
                            if fade_s > 0.1 && !is_live && dur_s > fade_s * 2.0 {
                                let t = (played_start + frames_consumed) as f64 / sr_f;
                                if t < fade_s {
                                    // Equal-power sine fade-in
                                    let u = (t / fade_s).clamp(0.0, 1.0);
                                    env = (u * std::f64::consts::FRAC_PI_2).sin() as f32;
                                } else if dur_s - t < fade_s {
                                    // Equal-power cosine fade-out
                                    let u = ((dur_s - t) / fade_s).clamp(0.0, 1.0);
                                    env = (u * std::f64::consts::FRAC_PI_2).sin() as f32;
                                }
                            }
                            let g = base_gain * env;
                            let (el, er) = eq.process_stereo(scratch[0], scratch[1]);
                            let (el, er) = parametric_eq.process_stereo(el, er);
                            if g > 1.001 {
                                (soft_limit_sample(el * g), soft_limit_sample(er * g))
                            } else {
                                ((el * g).clamp(-1.0, 1.0), (er * g).clamp(-1.0, 1.0))
                            }
                        } else {
                            (0.0, 0.0)
                        };

                        analyzer.push_mono((l + r) * 0.5);
                        let base = f * channels;
                        if channels == 1 {
                            data[base] = (l + r) * 0.5;
                        } else {
                            data[base] = l;
                            data[base + 1] = r;
                            for c in 2..channels {
                                data[base + c] = 0.0;
                            }
                        }
                    }

                    // Advance playback clock scaled by playback speed
                    let speed = if is_live { 1.0 } else { shared_cb.speed() as f64 };
                    let clock_advance = (frames_consumed as f64 * speed).round() as u64;
                    shared_cb
                        .samples_played
                        .fetch_add(clock_advance, Ordering::Relaxed);

                    if frames_consumed == 0
                        && shared_cb.eof_decoded.load(Ordering::Acquire)
                        && cons.occupied_len() == 0
                    {
                        shared_cb.is_playing.store(false, Ordering::Release);
                        shared_cb.track_ended.store(true, Ordering::Release);
                    }

                    frames_since_fft += frames;
                    if frames_since_fft >= 512 {
                        frames_since_fft = 0;
                        let bands = analyzer.compute_bands();
                        if let Some(mut guard) = shared_cb.spectrum.try_lock() {
                            *guard = bands;
                        }
                        let wave = analyzer.waveform_snapshot();
                        if let Some(mut wg) = shared_cb.waveform.try_lock() {
                            *wg = wave;
                        }
                        let bc_wave = analyzer.waveform_1024_u8();
                        if let Some(mut bg) = shared_cb.bc_waveform.try_lock() {
                            *bg = bc_wave;
                        }
                        let fill_pct = ((cons.occupied_len() as f32 / RING_CAPACITY_SAMPLES as f32)
                            * 100.0)
                            .clamp(0.0, 100.0) as u8;
                        if let Some(mut p) = shared_cb.pipeline.try_lock() {
                            p.buffer_fill_pct = fill_pct;
                            p.eq_active = eq.is_active() || parametric_eq.is_active();
                            p.resampled = p.source_sample_rate != p.output_sample_rate
                                || (shared_cb.speed() - 1.0).abs() > 0.01;
                            p.volume_attenuated = (base_gain - 1.0).abs() > 0.01;
                        }
                    }
                },
                move |err| {
                    tracing::warn!("cpal output stream error: {err}");
                },
                None,
            )
            .context("failed to build cpal output stream")?;

        stream.play().context("failed to start audio stream")?;
        self._stream = Some(stream);
        self.decoder_ctrl = Some(ctrl);
        self.decoder_thread = Some(handle);
        Ok(())
    }

    pub fn play(&self) {
        self.shared.is_playing.store(true, Ordering::Release);
    }

    pub fn pause(&self) {
        self.shared.is_playing.store(false, Ordering::Release);
    }

    pub fn butterchurn_waveform_u8(&self) -> [u8; BUTTERCHURN_WAVEFORM_SAMPLES] {
        *self.shared.bc_waveform.lock()
    }

    pub fn butterchurn_waveform_shared(&self) -> Arc<Mutex<[u8; BUTTERCHURN_WAVEFORM_SAMPLES]>> {
        // Clone latest snapshot helper for background threads
        Arc::new(Mutex::new(*self.shared.bc_waveform.lock()))
    }

    pub fn toggle_play_pause(&self) -> bool {
        let was = self.shared.is_playing.load(Ordering::Acquire);
        self.shared.is_playing.store(!was, Ordering::Release);
        !was
    }

    pub fn seek(&self, target_secs: f64) {
        if self.shared.is_live_stream.load(Ordering::Acquire) {
            return;
        }
        let clamped = target_secs.max(0.0);
        if let Some(ref ctrl) = self.decoder_ctrl {
            ctrl.seek_millis
                .store((clamped * 1000.0) as u64, Ordering::Release);
        }
    }

    pub fn set_volume(&self, volume: f32) {
        let v = volume.clamp(0.0, 1.5);
        self.shared.volume_bits.store(v.to_bits(), Ordering::Relaxed);
        if v > 0.0 {
            self.shared.muted.store(false, Ordering::Relaxed);
        }
    }

    pub fn set_speed(&self, speed: f32) {
        let s = speed.clamp(0.5, 2.0);
        self.shared.speed_bits.store(s.to_bits(), Ordering::Relaxed);
    }

    pub fn set_fade_secs(&self, secs: f32) {
        let s = secs.clamp(0.0, 12.0);
        self.shared.fade_secs_bits.store(s.to_bits(), Ordering::Relaxed);
    }

    pub fn set_replaygain_db(&self, gain_db: Option<f32>) {
        let lin = match gain_db {
            Some(db) => 10.0f32.powf(db.clamp(-18.0, 12.0) / 20.0),
            None => 1.0,
        };
        self.shared
            .replaygain_lin_bits
            .store(lin.to_bits(), Ordering::Relaxed);
    }

    pub fn toggle_mute(&self) -> bool {
        let was = self.shared.muted.load(Ordering::Relaxed);
        self.shared.muted.store(!was, Ordering::Relaxed);
        !was
    }

    pub fn set_eq(&self, enabled: bool, gains_db: [f32; 10]) {
        *self.shared.eq_settings.lock() = EqSettings { enabled, gains_db };
        self.shared.eq_dirty.store(true, Ordering::Release);
    }

    pub fn set_autoeq_profile(&self, profile_id: Option<String>) {
        *self.shared.autoeq_profile_id.lock() = profile_id;
        self.shared.eq_dirty.store(true, Ordering::Release);
    }

    pub fn autoeq_profile_id(&self) -> Option<String> {
        self.shared.autoeq_profile_id.lock().clone()
    }

    pub fn eq_settings(&self) -> EqSettings {
        self.shared.eq_settings.lock().clone()
    }

    pub fn position_secs(&self) -> f64 {
        let sr = self.shared.sample_rate.load(Ordering::Relaxed).max(1) as f64;
        self.shared.samples_played.load(Ordering::Relaxed) as f64 / sr
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        let has_stream = self._stream.is_some();
        let status = if !has_stream {
            PlaybackStatus::Stopped
        } else if self.shared.is_playing.load(Ordering::Acquire) {
            PlaybackStatus::Playing
        } else {
            PlaybackStatus::Paused
        };
        let duration_secs = self.shared.duration_millis.load(Ordering::Relaxed) as f64 / 1000.0;
        let track_ended = self.shared.track_ended.swap(false, Ordering::AcqRel);
        AudioSnapshot {
            status,
            position_secs: self.position_secs(),
            duration_secs,
            volume: self.shared.volume(),
            speed: self.shared.speed(),
            muted: self.shared.muted.load(Ordering::Relaxed),
            is_live_stream: self.shared.is_live_stream.load(Ordering::Acquire),
            track_ended,
            spectrum: *self.shared.spectrum.lock(),
            waveform: *self.shared.waveform.lock(),
            pipeline: self.shared.pipeline.lock().clone(),
            last_error: self.shared.last_error.lock().clone(),
        }
    }
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn choose_output_config(device: &cpal::Device, desired_sr: u32) -> Result<cpal::StreamConfig> {
    if let Ok(ranges) = device.supported_output_configs() {
        for range in ranges {
            if range.channels() >= 2
                && range.sample_format() == cpal::SampleFormat::F32
                && desired_sr >= range.min_sample_rate()
                && desired_sr <= range.max_sample_rate()
            {
                return Ok(range.with_sample_rate(desired_sr).into());
            }
        }
    }
    let def = device
        .default_output_config()
        .context("could not query default output config")?;
    Ok(def.into())
}

fn convert_to_interleaved_f32(buffer: &GenericAudioBufferRef<'_>, output: &mut Vec<f32>) {
    match buffer {
        GenericAudioBufferRef::F32(buf) => {
            let channels = buf.spec().channels().count();
            let frames = buf.frames();
            output.reserve(frames * channels);
            for frame in 0..frames {
                for ch in 0..channels {
                    output.push(buf.plane(ch).unwrap()[frame]);
                }
            }
        }
        GenericAudioBufferRef::F64(buf) => {
            let channels = buf.spec().channels().count();
            let frames = buf.frames();
            output.reserve(frames * channels);
            for frame in 0..frames {
                for ch in 0..channels {
                    output.push(buf.plane(ch).unwrap()[frame] as f32);
                }
            }
        }
        GenericAudioBufferRef::S16(buf) => {
            let channels = buf.spec().channels().count();
            let frames = buf.frames();
            output.reserve(frames * channels);
            for frame in 0..frames {
                for ch in 0..channels {
                    output.push(buf.plane(ch).unwrap()[frame].into_sample());
                }
            }
        }
        GenericAudioBufferRef::S24(buf) => {
            let channels = buf.spec().channels().count();
            let frames = buf.frames();
            output.reserve(frames * channels);
            for frame in 0..frames {
                for ch in 0..channels {
                    output.push(buf.plane(ch).unwrap()[frame].into_sample());
                }
            }
        }
        GenericAudioBufferRef::S32(buf) => {
            let channels = buf.spec().channels().count();
            let frames = buf.frames();
            output.reserve(frames * channels);
            for frame in 0..frames {
                for ch in 0..channels {
                    output.push(buf.plane(ch).unwrap()[frame].into_sample());
                }
            }
        }
        GenericAudioBufferRef::U8(buf) => {
            let channels = buf.spec().channels().count();
            let frames = buf.frames();
            output.reserve(frames * channels);
            for frame in 0..frames {
                for ch in 0..channels {
                    output.push(buf.plane(ch).unwrap()[frame].into_sample());
                }
            }
        }
        GenericAudioBufferRef::U16(buf) => {
            let channels = buf.spec().channels().count();
            let frames = buf.frames();
            output.reserve(frames * channels);
            for frame in 0..frames {
                for ch in 0..channels {
                    output.push(buf.plane(ch).unwrap()[frame].into_sample());
                }
            }
        }
        GenericAudioBufferRef::U24(buf) => {
            let channels = buf.spec().channels().count();
            let frames = buf.frames();
            output.reserve(frames * channels);
            for frame in 0..frames {
                for ch in 0..channels {
                    output.push(buf.plane(ch).unwrap()[frame].into_sample());
                }
            }
        }
        GenericAudioBufferRef::U32(buf) => {
            let channels = buf.spec().channels().count();
            let frames = buf.frames();
            output.reserve(frames * channels);
            for frame in 0..frames {
                for ch in 0..channels {
                    output.push(buf.plane(ch).unwrap()[frame].into_sample());
                }
            }
        }
        GenericAudioBufferRef::S8(buf) => {
            let channels = buf.spec().channels().count();
            let frames = buf.frames();
            output.reserve(frames * channels);
            for frame in 0..frames {
                for ch in 0..channels {
                    output.push(buf.plane(ch).unwrap()[frame].into_sample());
                }
            }
        }
    }
}

/// Reads `REPLAYGAIN_TRACK_GAIN` (falling back to `REPLAYGAIN_ALBUM_GAIN` or `R128_TRACK_GAIN`)
/// from embedded audio tags via `lofty`. Returns gain in dB if found.
pub fn read_replaygain_db(path: &Path) -> Option<f32> {
    use lofty::file::TaggedFileExt;
    use lofty::probe::Probe;
    use lofty::tag::ItemKey;

    let tagged = Probe::open(path).ok()?.guess_file_type().ok()?.read().ok()?;
    let mut track_gain: Option<f32> = None;
    let mut album_gain: Option<f32> = None;

    for tag in tagged.tags() {
        for item in tag.items() {
            let Some(val) = item.value().text() else {
                continue;
            };
            match item.key() {
                ItemKey::ReplayGainTrackGain => {
                    if let Some(db) = parse_gain_db(val) {
                        track_gain = Some(db);
                    }
                }
                ItemKey::ReplayGainAlbumGain => {
                    if let Some(db) = parse_gain_db(val) {
                        album_gain = Some(db);
                    }
                }
                _ => {}
            }
        }
    }
    track_gain.or(album_gain)
}

fn parse_gain_db(raw: &str) -> Option<f32> {
    let cleaned = raw
        .trim()
        .trim_end_matches("dB")
        .trim_end_matches("db")
        .trim_end_matches("DB")
        .trim();
    let db = cleaned.parse::<f32>().ok()?;
    if db.is_finite() {
        Some(db.clamp(-18.0, 12.0))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_play_pause_flips_shared_state() {
        let engine = AudioEngine::new();
        assert!(!engine.shared.is_playing.load(Ordering::Acquire));
        assert!(engine.toggle_play_pause());
        assert!(engine.shared.is_playing.load(Ordering::Acquire));
        assert!(!engine.toggle_play_pause());
        assert!(!engine.shared.is_playing.load(Ordering::Acquire));
    }

    #[test]
    fn seek_requests_millisecond_position_and_flush_flag_starts_false() {
        let mut engine = AudioEngine::new();
        assert!(!engine.shared.flush_ring.load(Ordering::Acquire));
        let ctrl = Arc::new(DecoderControl {
            stop: AtomicBool::new(false),
            seek_millis: AtomicU64::new(u64::MAX),
        });
        engine.decoder_ctrl = Some(ctrl.clone());
        engine.seek(12.5);
        assert_eq!(ctrl.seek_millis.load(Ordering::Acquire), 12_500);
        // Live streams ignore seeks
        engine.shared.is_live_stream.store(true, Ordering::Release);
        engine.seek(42.0);
        assert_eq!(ctrl.seek_millis.load(Ordering::Acquire), 12_500);
    }
}
