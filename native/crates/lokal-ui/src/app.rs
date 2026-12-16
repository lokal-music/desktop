use crate::theme::ThemeKind;
use crate::widgets::{ratio_from_x, ratio_from_y_inverted};
use gpui::{
    Bounds, Context, FocusHandle, Image, ImageFormat, IntoElement, KeyDownEvent, Pixels, Render,
    UniformListScrollHandle, Window,
};
use lokal_core::artwork::ArtworkPipeline;
use lokal_core::audio::{AudioDeviceInfo, AudioEngine, AudioSnapshot};
use lokal_core::db::{LokalDb, LokalPaths};
use lokal_core::dsp::EqPreset;
use lokal_core::library::{LibraryIndex, QualityFilter, SortOrder};
use lokal_core::lyrics::{fetch_lrclib, load_local_lyrics};
use lokal_core::media_keys::{MediaCommand, OsMediaControls};
use lokal_core::model::{LyricsDocument, PlaybackStatus, Playlist, RgbColor, Track};
use lokal_core::queue::PlayQueue;
use lokal_core::scanner::{ScanProgress, ScanResult, scan_folders};
use lokal_core::telemetry::RuntimeTelemetry;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const EMBEDDED_LOGO_PNG: &[u8] = include_bytes!("../../../../public/lokal-icon-sticker.png");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavPage {
    Home,
    Library,
    Albums,
    AlbumDetail(usize),
    Artists,
    ArtistDetail(usize),
    Liked,
    Playlist(String),
    AudioQuality,
    EngineEq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Details,
    Lyrics,
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullscreenMode {
    None,
    Player,
    Lyrics,
}

pub struct StartupPayload {
    pub db: LokalDb,
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub music_folders: Vec<PathBuf>,
    pub telemetry: RuntimeTelemetry,
}

impl StartupPayload {
    /// Runs BEFORE window creation so library data is already warm when GPUI paints frame 1.
    pub fn load_early(process_start: Instant) -> Self {
        let mut telemetry = RuntimeTelemetry::new(process_start);
        let paths = LokalPaths::resolve();
        telemetry.existing_db_attached = paths.imported_existing_db;
        telemetry.db_path_display = paths.db_path.to_string_lossy().into_owned();

        let db = LokalDb::open(paths).expect("failed to initialize Lokal SQLite database");
        let tracks = db.load_tracks().unwrap_or_default();
        let playlists = db.load_playlists().unwrap_or_default();
        let music_folders = db.get_music_folders();
        telemetry.db_load_ms = process_start.elapsed().as_secs_f64() * 1000.0;
        telemetry.refresh_memory();

        Self {
            db,
            tracks,
            playlists,
            music_folders,
            telemetry,
        }
    }
}

pub struct LokalApp {
    pub focus_handle: FocusHandle,
    pub db: LokalDb,
    pub library: LibraryIndex,
    pub playlists: Vec<Playlist>,
    pub artwork: ArtworkPipeline,
    pub audio: AudioEngine,
    pub snapshot: AudioSnapshot,
    pub queue: PlayQueue,
    pub media_keys: OsMediaControls,
    pub telemetry: RuntimeTelemetry,
    pub music_folders: Vec<PathBuf>,
    pub output_devices: Vec<AudioDeviceInfo>,

    pub page: NavPage,
    pub inspector_open: bool,
    pub inspector_tab: InspectorTab,
    pub fullscreen: FullscreenMode,
    pub theme: ThemeKind,

    pub search_query: String,
    pub search_focused: bool,
    pub quality_filter: QualityFilter,
    pub sort_order: SortOrder,
    pub filtered_tracks: Vec<usize>,
    pub library_scroll: UniformListScrollHandle,

    pub current_track_index: Option<usize>,
    pub current_dominant: RgbColor,
    pub current_lyrics: Option<LyricsDocument>,
    pub lyrics_loading: bool,
    lyrics_rx: Option<Receiver<(String, Option<(LyricsDocument, String)>)>>,

    pub eq_enabled: bool,
    pub eq_gains: [f32; 10],
    pub eq_preset: Option<EqPreset>,

    pub creating_playlist: bool,
    pub new_playlist_name: String,

    pub scan_progress: Option<Arc<ScanProgress>>,
    scan_rx: Option<Receiver<ScanResult>>,

    pub status_toast: Option<(String, Instant)>,
    pub logo_image: Arc<Image>,

    pub seek_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub vol_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub fs_seek_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub fs_vol_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub eq_band_bounds: [Rc<Cell<Option<Bounds<Pixels>>>>; 10],

    last_mem_refresh: Instant,
}

impl LokalApp {
    pub fn new(mut payload: StartupPayload, window: &mut Window, cx: &mut Context<Self>) -> Self {
        payload.telemetry.window_open_ms =
            payload.telemetry.process_start.elapsed().as_secs_f64() * 1000.0;

        let thumb_dir = payload.db.paths.thumb_cache_dir.clone();
        let library = LibraryIndex::from_tracks(payload.tracks);
        let audio = AudioEngine::new();
        let snapshot = audio.snapshot();
        let output_devices = AudioEngine::list_output_devices();

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let logo_image = Arc::new(Image::from_bytes(
            ImageFormat::Png,
            EMBEDDED_LOGO_PNG.to_vec(),
        ));

        let mut app = Self {
            focus_handle,
            db: payload.db,
            library,
            playlists: payload.playlists,
            artwork: ArtworkPipeline::new(thumb_dir),
            audio,
            snapshot,
            queue: PlayQueue::new(),
            media_keys: OsMediaControls::new(),
            telemetry: payload.telemetry,
            music_folders: payload.music_folders,
            output_devices,

            page: NavPage::Home,
            inspector_open: true,
            inspector_tab: InspectorTab::Details,
            fullscreen: FullscreenMode::None,
            theme: ThemeKind::Dark,

            search_query: String::new(),
            search_focused: false,
            quality_filter: QualityFilter::All,
            sort_order: SortOrder::RecentlyAdded,
            filtered_tracks: Vec::new(),
            library_scroll: UniformListScrollHandle::new(),

            current_track_index: None,
            current_dominant: RgbColor::DEFAULT_ACCENT,
            current_lyrics: None,
            lyrics_loading: false,
            lyrics_rx: None,

            eq_enabled: false,
            eq_gains: [0.0; 10],
            eq_preset: Some(EqPreset::Flat),

            creating_playlist: false,
            new_playlist_name: String::new(),

            scan_progress: None,
            scan_rx: None,

            status_toast: None,
            logo_image,

            seek_bounds: Rc::new(Cell::new(None)),
            vol_bounds: Rc::new(Cell::new(None)),
            fs_seek_bounds: Rc::new(Cell::new(None)),
            fs_vol_bounds: Rc::new(Cell::new(None)),
            eq_band_bounds: std::array::from_fn(|_| Rc::new(Cell::new(None))),

            last_mem_refresh: Instant::now(),
        };

        app.recompute_filtered_tracks();

        if app.telemetry.existing_db_attached && !app.library.tracks.is_empty() {
            app.toast(format!(
                "Loaded {} tracks from existing Lokal library in {:.0} ms",
                app.library.tracks.len(),
                app.telemetry.db_load_ms
            ));
        }

        // Start adaptive background ticker (33ms while playing, 200ms while idle)
        cx.spawn(async move |this, cx| {
            loop {
                let is_playing = this
                    .read_with(cx, |app, _| app.snapshot.status == PlaybackStatus::Playing)
                    .unwrap_or(false);
                let is_scanning = this
                    .read_with(cx, |app, _| app.scan_progress.is_some())
                    .unwrap_or(false);
                let delay = if is_playing {
                    Duration::from_millis(33)
                } else if is_scanning {
                    Duration::from_millis(80)
                } else {
                    Duration::from_millis(200)
                };
                cx.background_executor().timer(delay).await;
                let keep_going = this.update(cx, |app, cx| {
                    app.tick(cx);
                });
                if keep_going.is_err() {
                    break;
                }
            }
        })
        .detach();

        app
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some((msg.into(), Instant::now()));
    }

    pub fn active_toast(&self) -> Option<&str> {
        let (msg, at) = self.status_toast.as_ref()?;
        if at.elapsed() < Duration::from_secs(5) {
            Some(msg.as_str())
        } else {
            None
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let prev_status = self.snapshot.status;
        self.snapshot = self.audio.snapshot();

        if self.snapshot.track_ended {
            self.play_next(false, cx);
        }

        if prev_status != self.snapshot.status {
            self.media_keys
                .update_playback(self.snapshot.status, self.snapshot.position_secs);
        }

        // Poll OS media key commands (MPRIS / macOS Now Playing)
        for cmd in self.media_keys.poll_commands() {
            match cmd {
                MediaCommand::Play => self.audio.play(),
                MediaCommand::Pause => self.audio.pause(),
                MediaCommand::Toggle => {
                    self.audio.toggle_play_pause();
                }
                MediaCommand::Next => self.play_next(true, cx),
                MediaCommand::Previous => self.play_previous(cx),
                MediaCommand::Stop => self.audio.stop(),
                MediaCommand::SeekTo(secs) => self.audio.seek(secs),
            }
        }

        // Check completed background folder scan
        if let Some(ref rx) = self.scan_rx {
            if let Ok(result) = rx.try_recv() {
                self.scan_rx = None;
                self.scan_progress = None;
                let scanned_n = result.scanned.len();
                let skipped_n = result.skipped;
                let elapsed = result.elapsed_ms;
                if scanned_n > 0 {
                    let _ = self.db.upsert_scanned_tracks(&result.scanned);
                }
                if let Ok(all_tracks) = self.db.load_tracks() {
                    self.library = LibraryIndex::from_tracks(all_tracks);
                    self.recompute_filtered_tracks();
                }
                self.telemetry.last_scan_ms = Some(elapsed);
                self.telemetry.last_scan_count = scanned_n + skipped_n;
                self.toast(format!(
                    "Scanned {scanned_n} new ({skipped_n} unchanged) in {elapsed} ms"
                ));
                cx.notify();
            }
        }

        // Check completed background LRCLIB fetch
        if let Some(ref rx) = self.lyrics_rx {
            if let Ok((track_id, res)) = rx.try_recv() {
                self.lyrics_rx = None;
                self.lyrics_loading = false;
                let still_same = self
                    .current_track()
                    .map(|t| t.id == track_id)
                    .unwrap_or(false);
                if let Some((doc, raw)) = res {
                    let ltype = if doc.synced { "synced" } else { "plain" };
                    let _ = self.db.save_cached_lyrics(&track_id, ltype, &raw, &doc.source);
                    if still_same {
                        self.current_lyrics = Some(doc);
                    }
                } else if still_same {
                    self.toast("No lyrics found on LRCLIB for this track");
                }
                cx.notify();
            }
        }

        // Refresh process RSS memory every 2 seconds
        if self.last_mem_refresh.elapsed() >= Duration::from_secs(2) {
            self.last_mem_refresh = Instant::now();
            self.telemetry.refresh_memory();
            cx.notify();
        } else if self.snapshot.status == PlaybackStatus::Playing || self.scan_progress.is_some() {
            cx.notify();
        }
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.current_track_index
            .and_then(|i| self.library.tracks.get(i))
    }

    pub fn recompute_filtered_tracks(&mut self) {
        let subset: Option<Vec<usize>> = match &self.page {
            NavPage::Liked => Some(
                self.library
                    .tracks
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| t.liked.then_some(i))
                    .collect(),
            ),
            NavPage::Playlist(pl_id) => self.playlists.iter().find(|p| &p.id == pl_id).map(|pl| {
                pl.track_ids
                    .iter()
                    .filter_map(|tid| self.library.id_to_index.get(tid).copied())
                    .collect()
            }),
            NavPage::AlbumDetail(alb_idx) => self
                .library
                .albums
                .get(*alb_idx)
                .map(|a| a.track_indices.clone()),
            NavPage::ArtistDetail(art_idx) => self
                .library
                .artists
                .get(*art_idx)
                .map(|a| a.track_indices.clone()),
            _ => None,
        };

        self.filtered_tracks = self.library.filter_and_sort(
            &self.search_query,
            self.quality_filter,
            self.sort_order,
            subset.as_deref(),
        );
    }

    pub fn navigate(&mut self, page: NavPage, cx: &mut Context<Self>) {
        self.page = page;
        self.fullscreen = FullscreenMode::None;
        self.recompute_filtered_tracks();
        cx.notify();
    }

    pub fn set_quality_filter(&mut self, filter: QualityFilter, cx: &mut Context<Self>) {
        self.quality_filter = filter;
        self.recompute_filtered_tracks();
        cx.notify();
    }

    pub fn cycle_sort(&mut self, cx: &mut Context<Self>) {
        let idx = SortOrder::ALL
            .iter()
            .position(|&s| s == self.sort_order)
            .unwrap_or(0);
        self.sort_order = SortOrder::ALL[(idx + 1) % SortOrder::ALL.len()];
        self.recompute_filtered_tracks();
        cx.notify();
    }

    pub fn play_list(&mut self, indices: Vec<usize>, start_pos: usize, cx: &mut Context<Self>) {
        if let Some(track_idx) = self.queue.set_queue(indices, start_pos) {
            self.start_track_index(track_idx, cx);
        }
    }

    pub fn shuffle_all(&mut self, cx: &mut Context<Self>) {
        if self.library.tracks.is_empty() {
            self.toast("Add a music folder or create a demo track first");
            cx.notify();
            return;
        }
        let indices: Vec<usize> = (0..self.library.tracks.len()).collect();
        self.queue.shuffle = true;
        if let Some(track_idx) = self.queue.set_queue(indices, 0) {
            self.start_track_index(track_idx, cx);
        }
    }

    pub fn start_track_index(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let Some(track) = self.library.tracks.get(track_idx).cloned() else {
            return;
        };
        self.current_track_index = Some(track_idx);
        self.current_dominant = track
            .artwork_path
            .as_deref()
            .map(|p| self.artwork.dominant_color(p))
            .unwrap_or(RgbColor::DEFAULT_ACCENT);

        // Load local/cached lyrics instantly
        let cached = self.db.get_cached_lyrics(&track.id).ok().flatten();
        self.current_lyrics = load_local_lyrics(&track, cached);
        self.lyrics_loading = false;
        self.lyrics_rx = None;

        match self.audio.load_and_play(&track.file_path, 0.0) {
            Ok(()) => {
                let _ = self.db.increment_play_count(&track.id);
                if let Some(t) = self.library.tracks.get_mut(track_idx) {
                    t.play_count += 1;
                }
                self.snapshot = self.audio.snapshot();
                self.media_keys.update_metadata(&track);
                self.media_keys
                    .update_playback(PlaybackStatus::Playing, 0.0);
            }
            Err(e) => {
                self.toast(format!("Playback error: {e}"));
            }
        }
        cx.notify();
    }

    pub fn toggle_play_pause(&mut self, cx: &mut Context<Self>) {
        if self.current_track_index.is_none() {
            if !self.filtered_tracks.is_empty() {
                let list = self.filtered_tracks.clone();
                self.play_list(list, 0, cx);
            } else if !self.library.tracks.is_empty() {
                let list: Vec<usize> = (0..self.library.tracks.len()).collect();
                self.play_list(list, 0, cx);
            }
            return;
        }
        let now_playing = self.audio.toggle_play_pause();
        self.snapshot = self.audio.snapshot();
        self.media_keys.update_playback(
            if now_playing {
                PlaybackStatus::Playing
            } else {
                PlaybackStatus::Paused
            },
            self.snapshot.position_secs,
        );
        cx.notify();
    }

    pub fn play_next(&mut self, manual: bool, cx: &mut Context<Self>) {
        if let Some(next_idx) = self.queue.next(manual) {
            self.start_track_index(next_idx, cx);
        }
    }

    pub fn play_previous(&mut self, cx: &mut Context<Self>) {
        if self.snapshot.position_secs > 3.5 {
            self.audio.seek(0.0);
            cx.notify();
            return;
        }
        if let Some(prev_idx) = self.queue.previous() {
            self.start_track_index(prev_idx, cx);
        }
    }

    pub fn seek_by_ratio(&mut self, ratio: f32, cx: &mut Context<Self>) {
        let dur = self.effective_duration();
        if dur > 0.0 {
            self.audio.seek(dur * ratio.clamp(0.0, 1.0) as f64);
            self.snapshot = self.audio.snapshot();
            cx.notify();
        }
    }

    pub fn seek_from_click(&mut self, is_fullscreen: bool, x: Pixels, cx: &mut Context<Self>) {
        let slot = if is_fullscreen {
            &self.fs_seek_bounds
        } else {
            &self.seek_bounds
        };
        if let Some(r) = ratio_from_x(slot, x) {
            self.seek_by_ratio(r, cx);
        }
    }

    pub fn volume_from_click(&mut self, is_fullscreen: bool, x: Pixels, cx: &mut Context<Self>) {
        let slot = if is_fullscreen {
            &self.fs_vol_bounds
        } else {
            &self.vol_bounds
        };
        if let Some(r) = ratio_from_x(slot, x) {
            self.audio.set_volume(r);
            self.snapshot = self.audio.snapshot();
            cx.notify();
        }
    }

    pub fn eq_band_from_click(&mut self, band: usize, y: Pixels, cx: &mut Context<Self>) {
        if let Some(r) = ratio_from_y_inverted(&self.eq_band_bounds[band], y) {
            let db = (r * 24.0 - 12.0).clamp(-12.0, 12.0);
            let snapped = (db * 2.0).round() / 2.0;
            self.eq_gains[band] = snapped;
            self.eq_enabled = true;
            self.eq_preset = None;
            self.audio.set_eq(self.eq_enabled, self.eq_gains);
            cx.notify();
        }
    }

    pub fn apply_eq_preset(&mut self, preset: EqPreset, cx: &mut Context<Self>) {
        self.eq_gains = preset.gains_db();
        self.eq_enabled = preset != EqPreset::Flat;
        self.eq_preset = Some(preset);
        self.audio.set_eq(self.eq_enabled, self.eq_gains);
        cx.notify();
    }

    pub fn toggle_eq(&mut self, cx: &mut Context<Self>) {
        self.eq_enabled = !self.eq_enabled;
        self.audio.set_eq(self.eq_enabled, self.eq_gains);
        cx.notify();
    }

    pub fn select_output_device(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        match self.audio.set_output_device(name.clone()) {
            Ok(()) => {
                let label = name.unwrap_or_else(|| "System Default".to_string());
                self.toast(format!("Audio output switched to {label}"));
            }
            Err(e) => {
                self.toast(format!("Output switch failed: {e}"));
            }
        }
        cx.notify();
    }

    pub fn toggle_like(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let Some(track) = self.library.tracks.get_mut(track_idx) else {
            return;
        };
        track.liked = !track.liked;
        let liked = track.liked;
        let id = track.id.clone();
        let _ = self.db.set_liked(&id, liked);
        if liked {
            self.library.stats.liked_count += 1;
        } else {
            self.library.stats.liked_count = self.library.stats.liked_count.saturating_sub(1);
        }
        if matches!(self.page, NavPage::Liked) || self.quality_filter == QualityFilter::Liked {
            self.recompute_filtered_tracks();
        }
        cx.notify();
    }

    pub fn request_lrclib_lyrics(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        if self.lyrics_loading {
            return;
        }
        self.lyrics_loading = true;
        let (tx, rx) = mpsc::channel();
        self.lyrics_rx = Some(rx);
        std::thread::spawn(move || {
            let res = fetch_lrclib(&track);
            let _ = tx.send((track.id, res));
        });
        cx.notify();
    }

    pub fn pick_and_scan_folder(&mut self, cx: &mut Context<Self>) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Select Music Folder for Lokal")
            .pick_folder()
        {
            if !self.music_folders.contains(&folder) {
                self.music_folders.push(folder);
                let _ = self.db.save_music_folders(&self.music_folders);
            }
            self.start_background_scan(cx);
        }
    }

    pub fn start_background_scan(&mut self, cx: &mut Context<Self>) {
        if self.scan_progress.is_some() {
            return;
        }
        if self.music_folders.is_empty() {
            self.pick_and_scan_folder(cx);
            return;
        }
        let folders = self.music_folders.clone();
        let artwork_dir = self.db.paths.artwork_dir.clone();
        let existing_mtimes = self.db.existing_mtimes().unwrap_or_default();
        let progress = Arc::new(ScanProgress::default());
        let progress_bg = Arc::clone(&progress);
        let (tx, rx) = mpsc::channel();

        self.scan_progress = Some(progress);
        self.scan_rx = Some(rx);

        std::thread::spawn(move || {
            if let Ok(res) = scan_folders(&folders, &artwork_dir, &existing_mtimes, Some(progress_bg))
            {
                let _ = tx.send(res);
            }
        });
        cx.notify();
    }

    /// Synthesize a lush 24-bit/48kHz ambient synth chord demo WAV + synced ELRC lyrics
    /// so anyone can test native playback, FFT spectrum, EQ, and lyrics in one click!
    pub fn generate_demo_track(&mut self, cx: &mut Context<Self>) {
        let demo_dir = self.db.paths.data_dir.join("demo-tracks");
        let _ = std::fs::create_dir_all(&demo_dir);
        let wav_path = demo_dir.join("Lokal_Afterglow_Demo_24bit_48kHz.wav");
        let lrc_path = wav_path.with_extension("lrc");

        if !wav_path.exists() {
            if let Err(e) = write_ambient_demo_wav(&wav_path) {
                self.toast(format!("Failed to generate demo track: {e}"));
                cx.notify();
                return;
            }
        }
        let demo_lrc = "[ti:Afterglow Engine Demo]\n[ar:Lokal Native Rust]\n[00:00.50]<00:00.50>Welcome <00:01.20>to <00:01.60>Lokal <00:02.20>Rust <00:02.90>Alpha\n[00:04.50]<00:04.50>Native <00:05.10>Symphonia <00:05.90>decoding <00:06.70>at <00:07.10>48 kHz\n[00:08.50]<00:08.50>GPU-accelerated <00:09.60>GPUI <00:10.30>interface <00:11.00>with <00:11.40>zero <00:11.90>Chromium\n[00:13.00]<00:13.00>Try <00:13.50>the <00:13.90>10-band <00:14.60>biquad <00:15.20>EQ <00:15.70>and <00:16.10>live <00:16.60>FFT <00:17.20>spectrum\n[00:18.00]<00:18.00>Press <00:18.60>F <00:19.00>for <00:19.40>Fullscreen <00:20.20>or <00:20.60>L <00:21.00>for <00:21.40>Lyrics <00:22.00>Mode\n";
        let _ = std::fs::write(&lrc_path, demo_lrc);

        if !self.music_folders.contains(&demo_dir) {
            self.music_folders.push(demo_dir.clone());
            let _ = self.db.save_music_folders(&self.music_folders);
        }

        // Scan demo folder synchronously (single file, <5ms) and start playing immediately!
        let existing = self.db.existing_mtimes().unwrap_or_default();
        if let Ok(res) = scan_folders(&[demo_dir], &self.db.paths.artwork_dir, &existing, None) {
            if !res.scanned.is_empty() {
                let _ = self.db.upsert_scanned_tracks(&res.scanned);
            }
        }
        if let Ok(all) = self.db.load_tracks() {
            self.library = LibraryIndex::from_tracks(all);
            self.recompute_filtered_tracks();
        }
        let target_str = wav_path.to_string_lossy().into_owned();
        if let Some(pos) = self
            .library
            .tracks
            .iter()
            .position(|t| t.file_path == target_str)
        {
            self.play_list(vec![pos], 0, cx);
            self.inspector_open = true;
            self.inspector_tab = InspectorTab::Lyrics;
            self.toast("Playing 24-bit / 48 kHz synthesized demo track with word-synced lyrics!");
        }
        cx.notify();
    }

    pub fn commit_new_playlist(&mut self, cx: &mut Context<Self>) {
        let name = self.new_playlist_name.trim().to_string();
        self.creating_playlist = false;
        self.new_playlist_name.clear();
        if name.is_empty() {
            cx.notify();
            return;
        }
        if let Ok(pl) = self.db.create_playlist(&name) {
            let id = pl.id.clone();
            self.playlists.insert(0, pl);
            self.toast(format!("Created playlist \"{name}\""));
            self.navigate(NavPage::Playlist(id), cx);
        }
    }

    pub fn effective_duration(&self) -> f64 {
        if self.snapshot.duration_secs > 0.1 {
            self.snapshot.duration_secs
        } else {
            self.current_track()
                .map(|t| t.duration_secs)
                .unwrap_or(0.0)
        }
    }

    pub fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;

        // Inline playlist creator typing
        if self.creating_playlist {
            match key {
                "escape" => {
                    self.creating_playlist = false;
                    self.new_playlist_name.clear();
                    cx.notify();
                }
                "enter" => self.commit_new_playlist(cx),
                "backspace" => {
                    self.new_playlist_name.pop();
                    cx.notify();
                }
                _ => {
                    if !mods.control && !mods.platform {
                        if let Some(ref ch) = event.keystroke.key_char {
                            if !ch.chars().any(|c| c.is_control()) {
                                self.new_playlist_name.push_str(ch);
                                cx.notify();
                            }
                        }
                    }
                }
            }
            return;
        }

        // Ctrl+K / Cmd+K always toggles search focus
        if (mods.control || mods.platform) && key == "k" {
            self.search_focused = true;
            if matches!(self.page, NavPage::Home | NavPage::EngineEq | NavPage::AudioQuality) {
                self.page = NavPage::Library;
                self.recompute_filtered_tracks();
            }
            cx.notify();
            return;
        }

        // Search input typing mode
        if self.search_focused {
            match key {
                "escape" => {
                    self.search_focused = false;
                    cx.notify();
                }
                "enter" => {
                    self.search_focused = false;
                    if !matches!(self.page, NavPage::Library | NavPage::Liked | NavPage::Playlist(_)) {
                        self.page = NavPage::Library;
                        self.recompute_filtered_tracks();
                    }
                    cx.notify();
                }
                "backspace" => {
                    if mods.control || mods.platform {
                        self.search_query.clear();
                    } else {
                        self.search_query.pop();
                    }
                    self.recompute_filtered_tracks();
                    cx.notify();
                }
                _ => {
                    if !mods.control && !mods.platform {
                        if let Some(ref ch) = event.keystroke.key_char {
                            if !ch.chars().any(|c| c.is_control()) {
                                self.search_query.push_str(ch);
                                if matches!(self.page, NavPage::Home) {
                                    self.page = NavPage::Library;
                                }
                                self.recompute_filtered_tracks();
                                cx.notify();
                            }
                        }
                    }
                }
            }
            return;
        }

        // Global player shortcuts
        match key {
            "space" => self.toggle_play_pause(cx),
            "/" => {
                self.search_focused = true;
                cx.notify();
            }
            "escape" => {
                if self.fullscreen != FullscreenMode::None {
                    self.fullscreen = FullscreenMode::None;
                    cx.notify();
                }
            }
            "left" => {
                if mods.shift || mods.control {
                    self.play_previous(cx);
                } else {
                    self.audio.seek((self.snapshot.position_secs - 5.0).max(0.0));
                    cx.notify();
                }
            }
            "right" => {
                if mods.shift || mods.control {
                    self.play_next(true, cx);
                } else {
                    let dur = self.effective_duration();
                    self.audio.seek((self.snapshot.position_secs + 5.0).min(dur));
                    cx.notify();
                }
            }
            "up" => {
                self.audio.set_volume((self.snapshot.volume + 0.05).min(1.0));
                self.snapshot = self.audio.snapshot();
                cx.notify();
            }
            "down" => {
                self.audio.set_volume((self.snapshot.volume - 0.05).max(0.0));
                self.snapshot = self.audio.snapshot();
                cx.notify();
            }
            "m" => {
                self.audio.toggle_mute();
                self.snapshot = self.audio.snapshot();
                cx.notify();
            }
            "f" => {
                self.fullscreen = if self.fullscreen == FullscreenMode::Player {
                    FullscreenMode::None
                } else {
                    FullscreenMode::Player
                };
                cx.notify();
            }
            "l" => {
                self.fullscreen = if self.fullscreen == FullscreenMode::Lyrics {
                    FullscreenMode::None
                } else {
                    FullscreenMode::Lyrics
                };
                cx.notify();
            }
            "s" => {
                self.queue.toggle_shuffle();
                cx.notify();
            }
            "r" => {
                self.queue.cycle_repeat();
                cx.notify();
            }
            "i" => {
                self.inspector_open = !self.inspector_open;
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Render for LokalApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::views::render_root(self, window, cx)
    }
}

/// Generates a pleasant 24-bit 48 kHz stereo ambient synth chord progression (24 seconds).
fn write_ambient_demo_wav(path: &PathBuf) -> std::io::Result<()> {
    use std::io::Write;
    let sr: u32 = 48_000;
    let duration_secs: u32 = 24;
    let total_frames = sr * duration_secs;
    let channels: u16 = 2;
    let bits_per_sample: u16 = 24;
    let bytes_per_sample = (bits_per_sample / 8) as u32;
    let data_bytes = total_frames * channels as u32 * bytes_per_sample;
    let riff_size = 36 + data_bytes;

    let mut out = Vec::with_capacity((44 + data_bytes) as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * channels as u32 * bytes_per_sample).to_le_bytes());
    out.extend_from_slice(&(channels * (bits_per_sample / 8)).to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    // Warm synthwave chords (Am9 -> Fmaj7 -> Cmaj9 -> G6)
    let chords: [[f64; 4]; 4] = [
        [220.0, 261.63, 329.63, 493.88],
        [174.61, 220.0, 261.63, 329.63],
        [130.81, 196.0, 246.94, 293.66],
        [196.0, 246.94, 293.66, 329.63],
    ];

    let max_i24 = 8_388_607.0f64;
    for frame in 0..total_frames {
        let t = frame as f64 / sr as f64;
        let chord_idx = ((t / 6.0) as usize) % chords.len();
        let chord_t = t % 6.0;
        let env = (chord_t / 0.45).min(1.0) * ((6.0 - chord_t) / 0.6).min(1.0);
        let master_fade = (t / 0.8).min(1.0) * ((duration_secs as f64 - t) / 1.5).min(1.0);
        let lfo = 0.88 + 0.12 * (2.0 * std::f64::consts::PI * 0.4 * t).sin();

        let mut l = 0.0f64;
        let mut r = 0.0f64;
        for (i, &freq) in chords[chord_idx].iter().enumerate() {
            let detune = 1.0 + (i as f64 - 1.5) * 0.0018;
            let phase_l = 2.0 * std::f64::consts::PI * freq * t;
            let phase_r = 2.0 * std::f64::consts::PI * (freq * detune) * t;
            let harm = 0.65 * phase_l.sin() + 0.22 * (phase_l * 2.0).sin() + 0.08 * (phase_l * 3.0).sin();
            let harm_r = 0.65 * phase_r.sin() + 0.22 * (phase_r * 2.0).sin() + 0.08 * (phase_r * 3.0).sin();
            l += harm;
            r += harm_r;
        }
        // Subtle sub-bass pulse
        let bass = (2.0 * std::f64::consts::PI * (chords[chord_idx][0] * 0.5) * t).sin() * 0.45;
        let sample_l = ((l * 0.14 + bass * 0.22) * env * master_fade * lfo).clamp(-0.95, 0.95);
        let sample_r = ((r * 0.14 + bass * 0.22) * env * master_fade * lfo).clamp(-0.95, 0.95);

        for s in [sample_l, sample_r] {
            let v = (s * max_i24) as i32;
            let bytes = v.to_le_bytes();
            out.extend_from_slice(&bytes[0..3]);
        }
    }

    let mut f = std::fs::File::create(path)?;
    f.write_all(&out)?;
    Ok(())
}
