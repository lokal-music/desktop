//! Background muted `ffmpeg` music video frame decoder synced to Rust's `AudioEngine`.
//!
//! Outputs fixed `960x540` BGRA frames with `force_original_aspect_ratio=decrease,pad=...`
//! so every frame is guaranteed to be `960 * 540 * 4` bytes with perfect aspect ratio and
//! zero `ffprobe` latency. Sleeps at 0% CPU when closed; kills child `ffmpeg` cleanly on
//! stop/seek/drop so no orphan processes can leak.

use gpui::{RenderImage, Window};
use image::{Frame, RgbaImage};
use parking_lot::Mutex;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const VIDEO_W: usize = 960;
pub const VIDEO_H: usize = 540;
const FRAME_BYTES: usize = VIDEO_W * VIDEO_H * 4;
const FPS: f64 = 24.0;
const FRAME_DUR_SECS: f64 = 1.0 / FPS;

static VIDEO_READY_REV: AtomicU64 = AtomicU64::new(0);

pub fn ready_revision() -> u64 {
    VIDEO_READY_REV.load(Ordering::Acquire)
}

#[derive(Clone, Default)]
struct DecoderCommand {
    active: bool,
    playing: bool,
    source: Option<String>,
    target_video_secs: f64,
    command_gen: u64,
}

struct DecoderShared {
    cmd: std::sync::Mutex<DecoderCommand>,
    cvar: Condvar,
    stop: AtomicBool,
    latest_frame: Mutex<Option<Arc<RenderImage>>>,
    pending_drops: Mutex<Vec<Arc<RenderImage>>>,
    last_error: Mutex<Option<String>>,
}

pub struct MusicVideoDecoder {
    shared: Arc<DecoderShared>,
    worker: Option<JoinHandle<()>>,
    gen_counter: u64,
    last_source: Option<String>,
}

impl MusicVideoDecoder {
    pub fn new() -> Self {
        let shared = Arc::new(DecoderShared {
            cmd: std::sync::Mutex::new(DecoderCommand::default()),
            cvar: Condvar::new(),
            stop: AtomicBool::new(false),
            latest_frame: Mutex::new(None),
            pending_drops: Mutex::new(Vec::new()),
            last_error: Mutex::new(None),
        });
        let s = Arc::clone(&shared);
        let worker = std::thread::Builder::new()
            .name("lokal-video-decoder".into())
            .spawn(move || decoder_loop(s))
            .ok();
        Self {
            shared,
            worker,
            gen_counter: 0,
            last_source: None,
        }
    }

    pub fn sync(&mut self, source: Option<&str>, target_video_secs: f64, playing: bool) {
        let active = source.is_some();
        let src_changed = self.last_source.as_deref() != source;
        if src_changed {
            self.last_source = source.map(str::to_string);
            self.gen_counter += 1;
            *self.shared.last_error.lock() = None;
            if let Some(old) = self.shared.latest_frame.lock().take() {
                self.shared.pending_drops.lock().push(old);
            }
        }
        let mut cmd = self.shared.cmd.lock().unwrap_or_else(|e| e.into_inner());
        cmd.active = active;
        cmd.playing = playing;
        cmd.source = self.last_source.clone();
        cmd.target_video_secs = target_video_secs.max(0.0);
        cmd.command_gen = self.gen_counter;
        self.shared.cvar.notify_all();
    }

    pub fn stop_playback(&mut self) {
        self.sync(None, 0.0, false);
    }

    pub fn current_frame(&self) -> Option<Arc<RenderImage>> {
        self.shared.latest_frame.lock().clone()
    }

    pub fn last_error(&self) -> Option<String> {
        self.shared.last_error.lock().clone()
    }

    pub fn drain_dropped_images(&self, window: &mut Window) {
        let drained = std::mem::take(&mut *self.shared.pending_drops.lock());
        for img in drained {
            let _ = window.drop_image(img);
        }
    }
}

impl Default for MusicVideoDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MusicVideoDecoder {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.cvar.notify_all();
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

fn spawn_ffmpeg(source: &str, start_secs: f64) -> Result<Child, String> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-ss",
        &format!("{start_secs:.3}"),
        "-i",
        source,
        "-an",
        "-vf",
        &format!(
            "fps={FPS},scale={VIDEO_W}:{VIDEO_H}:force_original_aspect_ratio=decrease:flags=fast_bilinear,pad={VIDEO_W}:{VIDEO_H}:(ow-iw)/2:(oh-ih)/2:black"
        ),
        "-pix_fmt",
        "bgra",
        "-f",
        "rawvideo",
        "pipe:1",
    ]);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|e| format!("ffmpeg spawn failed: {e}"))
}

fn kill_child(child: &mut Option<Child>) {
    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn decoder_loop(shared: Arc<DecoderShared>) {
    let mut child: Option<Child> = None;
    let mut active_gen = u64::MAX;
    let mut active_source = String::new();
    let mut decoded_pos_secs = 0.0f64;
    let mut frame_buf = vec![0u8; FRAME_BYTES];
    let mut last_sync_wall = Instant::now();

    while !shared.stop.load(Ordering::Acquire) {
        let cmd = {
            let mut guard = shared.cmd.lock().unwrap_or_else(|e| e.into_inner());
            while !shared.stop.load(Ordering::Acquire) && !guard.active {
                kill_child(&mut child);
                active_source.clear();
                guard = shared.cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
            guard.clone()
        };
        if shared.stop.load(Ordering::Acquire) {
            break;
        }
        let Some(ref src) = cmd.source else {
            kill_child(&mut child);
            continue;
        };

        let drift = decoded_pos_secs - cmd.target_video_secs;
        let need_spawn = child.is_none()
            || active_gen != cmd.command_gen
            || active_source != *src
            || (drift.abs() > 0.85 && cmd.playing);

        if need_spawn {
            kill_child(&mut child);
            match spawn_ffmpeg(src, cmd.target_video_secs) {
                Ok(c) => {
                    child = Some(c);
                    active_gen = cmd.command_gen;
                    active_source = src.clone();
                    decoded_pos_secs = cmd.target_video_secs;
                    last_sync_wall = Instant::now();
                }
                Err(err) => {
                    *shared.last_error.lock() = Some(err);
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }
            }
        }

        // If paused, hold current frame on screen and sleep cleanly without killing ffmpeg
        if !cmd.playing && drift.abs() <= 0.85 {
            std::thread::sleep(Duration::from_millis(40));
            last_sync_wall = Instant::now();
            continue;
        }

        // If ahead of audio clock, pace frame publication
        if cmd.playing && drift > 0.04 && drift <= 0.85 {
            std::thread::sleep(Duration::from_secs_f64((drift - 0.02).clamp(0.005, 0.08)));
            continue;
        }

        let Some(ref mut c) = child else {
            continue;
        };
        let Some(stdout) = c.stdout.as_mut() else {
            kill_child(&mut child);
            continue;
        };

        if stdout.read_exact(&mut frame_buf).is_err() {
            // EOF or error — wait until target changes or track ends
            kill_child(&mut child);
            std::thread::sleep(Duration::from_millis(120));
            continue;
        }
        decoded_pos_secs += FRAME_DUR_SECS;

        // If slightly behind, skip publishing 1 frame to catch up smoothly
        if cmd.playing && drift < -0.10 {
            continue;
        }

        if let Some(rgba) = RgbaImage::from_raw(VIDEO_W as u32, VIDEO_H as u32, frame_buf.clone()) {
            let render_img = Arc::new(RenderImage::new(vec![Frame::new(rgba)]));
            let prev = shared.latest_frame.lock().replace(render_img);
            if let Some(old) = prev {
                shared.pending_drops.lock().push(old);
            }
            VIDEO_READY_REV.fetch_add(1, Ordering::Release);
        }

        let elapsed = last_sync_wall.elapsed().as_secs_f64();
        last_sync_wall = Instant::now();
        if cmd.playing && elapsed < FRAME_DUR_SECS * 0.5 {
            std::thread::sleep(Duration::from_secs_f64(
                (FRAME_DUR_SECS - elapsed).clamp(0.002, 0.04),
            ));
        }
    }

    kill_child(&mut child);
}

// ---------------------------------------------------------------------------
// Lightweight 320x180 muted hover video preview loop for Videos page cards
// ---------------------------------------------------------------------------

pub const PREVIEW_W: usize = 320;
pub const PREVIEW_H: usize = 180;
const PREVIEW_FRAME_BYTES: usize = PREVIEW_W * PREVIEW_H * 4;
const PREVIEW_FPS: f64 = 10.0;

pub struct HoverVideoPreview {
    pub hovered_video_id: Option<String>,
    pub hover_started_at: Option<Instant>,
    pub hovered_local_path: Option<String>,
    pub hovered_duration_secs: f64,
    active_source: Option<String>,
    latest_frame: Arc<Mutex<Option<Arc<RenderImage>>>>,
    pending_drops: Arc<Mutex<Vec<Arc<RenderImage>>>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Default for HoverVideoPreview {
    fn default() -> Self {
        Self::new()
    }
}

impl HoverVideoPreview {
    pub fn new() -> Self {
        Self {
            hovered_video_id: None,
            hover_started_at: None,
            hovered_local_path: None,
            hovered_duration_secs: 0.0,
            active_source: None,
            latest_frame: Arc::new(Mutex::new(None)),
            pending_drops: Arc::new(Mutex::new(Vec::new())),
            stop_flag: Arc::new(AtomicBool::new(true)),
            worker: None,
        }
    }

    pub fn set_hover(&mut self, video_id: Option<String>, local_path: Option<String>, duration_secs: f64) {
        if self.hovered_video_id == video_id {
            return;
        }
        self.stop_worker();
        self.hovered_video_id = video_id.clone();
        self.hover_started_at = video_id.as_ref().map(|_| Instant::now());
        self.hovered_local_path = local_path.clone();
        self.hovered_duration_secs = duration_secs;
        self.active_source = local_path;
    }

    pub fn tick(&mut self, window: &mut Window) {
        let drops: Vec<Arc<RenderImage>> = self.pending_drops.lock().drain(..).collect();
        for img in drops {
            let _ = window.drop_image(img);
        }

        let Some(ref started) = self.hover_started_at else {
            return;
        };
        if started.elapsed() < Duration::from_millis(400) {
            return;
        }
        if let Some(src) = self.active_source.clone() {
            if self.worker.is_none() && std::path::Path::new(&src).exists() {
                let stop = Arc::new(AtomicBool::new(false));
                self.stop_flag = Arc::clone(&stop);
                let latest = Arc::clone(&self.latest_frame);
                let drops = Arc::clone(&self.pending_drops);
                let start_at = if self.hovered_duration_secs > 30.0 {
                    (self.hovered_duration_secs * 0.25).clamp(15.0, 90.0)
                } else {
                    0.0
                };
                self.worker = std::thread::Builder::new()
                    .name("lokal-video-preview".into())
                    .spawn(move || {
                        preview_loop(&src, start_at, stop, latest, drops);
                    })
                    .ok();
            }
        }
    }

    pub fn current_frame(&self) -> Option<Arc<RenderImage>> {
        self.latest_frame.lock().clone()
    }

    pub fn storyboard_index(&self) -> Option<u8> {
        let started = self.hover_started_at?;
        let elapsed_ms = started.elapsed().as_millis();
        if elapsed_ms < 400 {
            return None;
        }
        Some((((elapsed_ms - 400) / 1100) % 3 + 1) as u8)
    }

    fn stop_worker(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        if let Some(old) = self.latest_frame.lock().take() {
            self.pending_drops.lock().push(old);
        }
    }
}

impl Drop for HoverVideoPreview {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

fn preview_loop(
    source: &str,
    start_secs: f64,
    stop: Arc<AtomicBool>,
    latest: Arc<Mutex<Option<Arc<RenderImage>>>>,
    drops: Arc<Mutex<Vec<Arc<RenderImage>>>>,
) {
    let ss = format!("{start_secs:.2}");
    let vf = format!(
        "scale={PREVIEW_W}:{PREVIEW_H}:force_original_aspect_ratio=increase,crop={PREVIEW_W}:{PREVIEW_H},fps={PREVIEW_FPS}"
    );
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-nostdin",
        "-loglevel",
        "error",
        "-ss",
        &ss,
        "-i",
        source,
        "-t",
        "12",
        "-an",
        "-sn",
        "-vf",
        &vf,
        "-f",
        "rawvideo",
        "-pix_fmt",
        "bgra",
        "-",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(mut child) = cmd.spawn() else {
        return;
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return;
    };
    let mut buf = vec![0u8; PREVIEW_FRAME_BYTES];
    let frame_dur = Duration::from_secs_f64(1.0 / PREVIEW_FPS);
    while !stop.load(Ordering::Acquire) {
        let t0 = Instant::now();
        if stdout.read_exact(&mut buf).is_err() {
            break;
        }
        if let Some(rgba) = RgbaImage::from_raw(PREVIEW_W as u32, PREVIEW_H as u32, buf.clone()) {
            let render_img = Arc::new(RenderImage::new(vec![Frame::new(rgba)]));
            if let Some(prev) = latest.lock().replace(render_img) {
                drops.lock().push(prev);
            }
            VIDEO_READY_REV.fetch_add(1, Ordering::Release);
        }
        if let Some(rem) = frame_dur.checked_sub(t0.elapsed()) {
            std::thread::sleep(rem);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}
