use crate::theme::ThemeKind;
use crate::widgets::{ratio_from_x, ratio_from_y_inverted};
use gpui::{
    Bounds, Context, FocusHandle, Image, ImageFormat, IntoElement, KeyDownEvent, Pixels, Render,
    UniformListScrollHandle, Window,
};
use lokal_core::artwork::ArtworkPipeline;
use lokal_core::audio::{AudioDeviceInfo, AudioEngine, AudioSnapshot};
use lokal_core::cast::{CastDevice, cast_url_to_renderer, discover_upnp_renderers, stop_renderer};
use lokal_core::db::{LokalDb, LokalPaths};
use lokal_core::discord::DiscordRpc;
use lokal_core::dsp::EqPreset;
use lokal_core::library::{LibraryIndex, QualityFilter, SortOrder};
use lokal_core::lyrics::{LyricsProvider, fetch_online_lyrics, load_local_lyrics, parse_lyrics};
use lokal_core::media_keys::{MediaCommand, OsMediaControls};
use lokal_core::model::{LyricsDocument, PlaybackStatus, Playlist, RgbColor, Track};
use lokal_core::online::{
    DownloadJob, DownloadStatus, InstalledAddon, OnlineSource, OnlineTrack, download_online_track,
    download_url_ytdlp, fetch_addon_manifest, resolve_stream_url, search_online, ytdlp_available,
};
use lokal_core::playlists::{SmartPlaylistKind, export_m3u8, import_m3u_matching};
use lokal_core::queue::PlayQueue;
use lokal_core::radio::{RADIO_GENRES, fetch_stations};
use lokal_core::recap::{PlayHistoryRow, RecapPeriod, RecapReport, build_recap};
use lokal_core::remote_server::{
    RemoteCommand, RemoteServer, RemoteStateSnapshot, RemoteTrackSummary,
};
use lokal_core::scanner::{ScanProgress, ScanResult, scan_folders};
use lokal_core::scrobble::submit_listenbrainz;
use lokal_core::settings::{AppSettings, RadioStation};
use lokal_core::spectral::analyze_file_spectrum;
use lokal_core::tagger::{TagEdit, write_audio_tags};
use lokal_core::telemetry::RuntimeTelemetry;
use lokal_core::watcher::LibraryWatcher;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const EMBEDDED_LOGO_PNG: &[u8] = include_bytes!("../../../../public/lokal-icon-sticker.png");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavPage {
    Home,
    Library,
    Online,
    Recap,
    Albums,
    AlbumDetail(usize),
    Artists,
    ArtistDetail(usize),
    Genres,
    GenreDetail(usize),
    Radio,
    CastRemote,
    Liked,
    SmartPlaylist(SmartPlaylistKind),
    Playlist(String),
    AudioQuality,
    EngineEq,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeTab {
    Overview,
    Mixes,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Library,
    Playback,
    Addons,
    Integrations,
    Shortcuts,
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
    Visualizer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualizerStyle {
    SpectrumBars,
    MirroredWaves,
    OrbitalPulse,
    PrismMatrix,
}

impl VisualizerStyle {
    pub const ALL: [Self; 4] = [
        Self::SpectrumBars,
        Self::MirroredWaves,
        Self::OrbitalPulse,
        Self::PrismMatrix,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SpectrumBars => "Spectrum",
            Self::MirroredWaves => "Waves",
            Self::OrbitalPulse => "Orbital",
            Self::PrismMatrix => "Prism LED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextInputTarget {
    None,
    GlobalSearch,
    NewPlaylist,
    RadioSearch,
    OnlineSearch,
    PasteLink,
    AddonManifestUrl,
    ListenBrainzToken,
    TagTitle,
    TagArtist,
    TagAlbum,
    TagGenre,
    TagYear,
}

#[derive(Debug, Default)]
pub struct SpectralAuditProgress {
    pub total: AtomicUsize,
    pub checked: AtomicUsize,
    pub suspect: AtomicUsize,
    pub done: AtomicBool,
}

pub struct StartupPayload {
    pub db: LokalDb,
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub play_history: Vec<PlayHistoryRow>,
    pub music_folders: Vec<PathBuf>,
    pub settings: AppSettings,
    pub telemetry: RuntimeTelemetry,
}

impl StartupPayload {
    /// Runs BEFORE window creation so library data & settings are already warm when GPUI paints frame 1.
    pub fn load_early(process_start: Instant) -> Self {
        let mut telemetry = RuntimeTelemetry::new(process_start);
        let paths = LokalPaths::resolve();
        telemetry.existing_db_attached = paths.imported_existing_db;
        telemetry.db_path_display = paths.db_path.to_string_lossy().into_owned();

        let db = LokalDb::open(paths).expect("failed to initialize Lokal SQLite database");
        let tracks = db.load_tracks().unwrap_or_default();
        let playlists = db.load_playlists().unwrap_or_default();
        let play_history = db.load_play_history().unwrap_or_default();
        let music_folders = db.get_music_folders();
        let settings = AppSettings::load(&db);
        telemetry.db_load_ms = process_start.elapsed().as_secs_f64() * 1000.0;
        telemetry.refresh_memory();

        Self {
            db,
            tracks,
            playlists,
            play_history,
            music_folders,
            settings,
            telemetry,
        }
    }
}

pub struct LokalApp {
    pub focus_handle: FocusHandle,
    pub db: LokalDb,
    pub library: LibraryIndex,
    pub playlists: Vec<Playlist>,
    pub play_history: Vec<PlayHistoryRow>,
    pub settings: AppSettings,
    pub artwork: ArtworkPipeline,
    pub audio: AudioEngine,
    pub snapshot: AudioSnapshot,
    pub queue: PlayQueue,
    pub media_keys: OsMediaControls,
    pub discord_rpc: DiscordRpc,
    pub remote_server: Option<RemoteServer>,
    pub watcher: LibraryWatcher,
    pub telemetry: RuntimeTelemetry,
    pub music_folders: Vec<PathBuf>,
    pub output_devices: Vec<AudioDeviceInfo>,

    pub page: NavPage,
    pub home_tab: HomeTab,
    pub settings_tab: SettingsTab,
    pub inspector_open: bool,
    pub inspector_tab: InspectorTab,
    pub fullscreen: FullscreenMode,
    pub visualizer_style: VisualizerStyle,
    pub theme: ThemeKind,

    pub input_target: TextInputTarget,
    pub search_query: String,
    pub quality_filter: QualityFilter,
    pub sort_order: SortOrder,
    pub filtered_tracks: Vec<usize>,
    pub library_scroll: UniformListScrollHandle,

    pub current_track_index: Option<usize>,
    pub active_station: Option<RadioStation>,
    pub current_dominant: RgbColor,
    pub current_lyrics: Option<LyricsDocument>,
    pub lyrics_provider: LyricsProvider,
    pub lyrics_loading: bool,
    lyrics_rx: Option<Receiver<(String, Option<(LyricsDocument, String)>)>>,
    scrobbled_current_track: bool,

    pub eq_enabled: bool,
    pub eq_gains: [f32; 10],
    pub eq_preset: Option<EqPreset>,

    pub new_playlist_name: String,
    pub show_add_to_playlist: bool,

    // Inline Tag Editor state
    pub editing_tags: bool,
    pub tag_title: String,
    pub tag_artist: String,
    pub tag_album: String,
    pub tag_genre: String,
    pub tag_year: String,

    // Recap state
    pub recap_period: RecapPeriod,
    pub recap_report: RecapReport,

    // Internet Radio state
    pub radio_genre: String,
    pub radio_search: String,
    pub radio_stations: Vec<RadioStation>,
    pub radio_loading: bool,
    pub radio_show_favorites: bool,
    radio_rx: Option<Receiver<Result<Vec<RadioStation>, String>>>,

    // Online Search, Addons & Downloader state
    pub ytdlp_installed: bool,
    pub online_source: OnlineSource,
    pub online_query: String,
    pub online_results: Vec<OnlineTrack>,
    pub online_searching: bool,
    pub paste_link_url: String,
    pub addon_manifest_input: String,
    pub downloads: Vec<DownloadJob>,
    online_search_rx: Option<Receiver<Result<Vec<OnlineTrack>, String>>>,
    online_stream_rx: Option<Receiver<(String, Result<(String, Option<String>), String>)>>,
    download_rx: Option<Receiver<(String, Result<PathBuf, String>)>>,
    addon_install_rx: Option<Receiver<Result<InstalledAddon, String>>>,

    // UPnP / DLNA Cast state
    pub cast_devices: Vec<CastDevice>,
    pub cast_scanning: bool,
    pub active_cast_device: Option<CastDevice>,
    cast_scan_rx: Option<Receiver<Result<Vec<CastDevice>, String>>>,

    // Background Scan & Spectral Fake-FLAC Audit
    pub scan_progress: Option<Arc<ScanProgress>>,
    scan_rx: Option<Receiver<ScanResult>>,
    pub spectral_progress: Option<Arc<SpectralAuditProgress>>,
    spectral_rx: Option<Receiver<Vec<(String, String, Option<u32>)>>>,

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
        audio.set_volume(payload.settings.volume);
        audio.set_speed(payload.settings.playback_speed);
        audio.set_fade_secs(payload.settings.crossfade_secs);
        audio.set_eq(payload.settings.eq_enabled, payload.settings.eq_gains);
        let snapshot = audio.snapshot();
        let output_devices = AudioEngine::list_output_devices();

        let mut queue = PlayQueue::new();
        queue.shuffle = payload.settings.shuffle;
        queue.repeat = payload.settings.repeat_mode();

        let mut watcher = LibraryWatcher::new();
        if payload.settings.watch_folders {
            watcher.watch_folders(&payload.music_folders);
        }

        let remote_server = if payload.settings.remote_server_enabled {
            RemoteServer::start(payload.settings.remote_port).ok()
        } else {
            None
        };

        let theme = match payload.settings.theme.as_str() {
            "oled" => ThemeKind::Oled,
            "midnight" => ThemeKind::Midnight,
            "warm" => ThemeKind::Warm,
            "light" => ThemeKind::Light,
            _ => ThemeKind::Dark,
        };

        let recap_report = build_recap(&payload.play_history, &library, RecapPeriod::Month);

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let logo_image = Arc::new(Image::from_bytes(
            ImageFormat::Png,
            EMBEDDED_LOGO_PNG.to_vec(),
        ));

        let eq_enabled = payload.settings.eq_enabled;
        let eq_gains = payload.settings.eq_gains;
        let inspector_open = payload.settings.inspector_open;
        let ytdlp_installed = ytdlp_available();

        let mut app = Self {
            focus_handle,
            db: payload.db,
            library,
            playlists: payload.playlists,
            play_history: payload.play_history,
            settings: payload.settings,
            artwork: ArtworkPipeline::new(thumb_dir),
            audio,
            snapshot,
            queue,
            media_keys: OsMediaControls::new(),
            discord_rpc: DiscordRpc::new(None),
            remote_server,
            watcher,
            telemetry: payload.telemetry,
            music_folders: payload.music_folders,
            output_devices,

            page: NavPage::Home,
            home_tab: HomeTab::Overview,
            settings_tab: SettingsTab::Appearance,
            inspector_open,
            inspector_tab: InspectorTab::Details,
            fullscreen: FullscreenMode::None,
            visualizer_style: VisualizerStyle::SpectrumBars,
            theme,

            input_target: TextInputTarget::None,
            search_query: String::new(),
            quality_filter: QualityFilter::All,
            sort_order: SortOrder::RecentlyAdded,
            filtered_tracks: Vec::new(),
            library_scroll: UniformListScrollHandle::new(),

            current_track_index: None,
            active_station: None,
            current_dominant: RgbColor::DEFAULT_ACCENT,
            current_lyrics: None,
            lyrics_provider: LyricsProvider::Auto,
            lyrics_loading: false,
            lyrics_rx: None,
            scrobbled_current_track: false,

            eq_enabled,
            eq_gains,
            eq_preset: if eq_gains.iter().all(|g| g.abs() < 0.05) {
                Some(EqPreset::Flat)
            } else {
                None
            },

            new_playlist_name: String::new(),
            show_add_to_playlist: false,

            editing_tags: false,
            tag_title: String::new(),
            tag_artist: String::new(),
            tag_album: String::new(),
            tag_genre: String::new(),
            tag_year: String::new(),

            recap_period: RecapPeriod::Month,
            recap_report,

            radio_genre: RADIO_GENRES[0].to_string(),
            radio_search: String::new(),
            radio_stations: Vec::new(),
            radio_loading: false,
            radio_show_favorites: false,
            radio_rx: None,

            ytdlp_installed,
            online_source: OnlineSource::All,
            online_query: String::new(),
            online_results: Vec::new(),
            online_searching: false,
            paste_link_url: String::new(),
            addon_manifest_input: String::new(),
            downloads: Vec::new(),
            online_search_rx: None,
            online_stream_rx: None,
            download_rx: None,
            addon_install_rx: None,

            cast_devices: Vec::new(),
            cast_scanning: false,
            active_cast_device: None,
            cast_scan_rx: None,

            scan_progress: None,
            scan_rx: None,
            spectral_progress: None,
            spectral_rx: None,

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
        app.sync_remote_library();

        if app.telemetry.existing_db_attached && !app.library.tracks.is_empty() {
            app.toast(format!(
                "Loaded {} tracks from existing Lokal library in {:.0} ms",
                app.library.tracks.len(),
                app.telemetry.db_load_ms
            ));
        }

        // Start adaptive background ticker (33ms while playing, 80ms scanning, 200ms idle)
        cx.spawn(async move |this, cx| {
            loop {
                let fast = this
                    .read_with(cx, |app, _| {
                        app.snapshot.status == PlaybackStatus::Playing
                    })
                    .unwrap_or(false);
                let busy = this
                    .read_with(cx, |app, _| {
                        app.scan_progress.is_some()
                            || app.spectral_progress.is_some()
                            || app.radio_loading
                            || app.lyrics_loading
                    })
                    .unwrap_or(false);
                let delay = if fast {
                    Duration::from_millis(33)
                } else if busy {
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

    pub fn save_settings(&mut self) {
        self.settings.theme = match self.theme {
            ThemeKind::Dark => "dark",
            ThemeKind::Oled => "oled",
            ThemeKind::Midnight => "midnight",
            ThemeKind::Warm => "warm",
            ThemeKind::Light => "light",
        }
        .to_string();
        self.settings.volume = self.snapshot.volume;
        self.settings.shuffle = self.queue.shuffle;
        self.settings.set_repeat_mode(self.queue.repeat);
        self.settings.eq_enabled = self.eq_enabled;
        self.settings.eq_gains = self.eq_gains;
        self.settings.inspector_open = self.inspector_open;
        self.settings.save(&self.db);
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

        if self.snapshot.track_ended && self.active_station.is_none() {
            self.play_next(false, cx);
        }

        if prev_status != self.snapshot.status {
            self.media_keys
                .update_playback(self.snapshot.status, self.snapshot.position_secs);
        }

        // Scrobble + record play_history once 50% or 120s of a local track has played
        if !self.scrobbled_current_track
            && self.active_station.is_none()
            && self.snapshot.status == PlaybackStatus::Playing
        {
            let dur = self.effective_duration();
            let pos = self.snapshot.position_secs;
            let threshold = if dur > 20.0 {
                (dur * 0.5).min(120.0)
            } else {
                10.0
            };
            if pos >= threshold {
                self.scrobbled_current_track = true;
                if let Some(track) = self.current_track().cloned() {
                    let secs = pos.round() as u64;
                    let _ = self.db.record_play_history(&track.id, secs);
                    self.play_history.insert(
                        0,
                        PlayHistoryRow {
                            track_id: track.id.clone(),
                            seconds_played: secs,
                            played_at: chrono::Utc::now().timestamp(),
                        },
                    );
                    if self.page == NavPage::Recap {
                        self.recap_report =
                            build_recap(&self.play_history, &self.library, self.recap_period);
                    }
                    if self.settings.listenbrainz_enabled
                        && !self.settings.listenbrainz_token.trim().is_empty()
                    {
                        let tok = self.settings.listenbrainz_token.clone();
                        std::thread::spawn(move || {
                            submit_listenbrainz(&tok, &track, false);
                        });
                    }
                }
            }
        }

        // Poll live music folder watcher
        if self.settings.watch_folders && self.watcher.take_dirty() && self.scan_progress.is_none() {
            self.start_background_scan(cx);
        }

        // Poll OS media key commands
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
                self.reload_library_from_db();
                self.telemetry.last_scan_ms = Some(elapsed);
                self.telemetry.last_scan_count = scanned_n + skipped_n;
                self.toast(format!(
                    "Scanned {scanned_n} new ({skipped_n} unchanged) in {elapsed} ms"
                ));
                cx.notify();
            }
        }

        // Check completed pure-Rust Spectral Fake-FLAC Audit
        if let Some(ref rx) = self.spectral_rx {
            if let Ok(results) = rx.try_recv() {
                self.spectral_rx = None;
                self.spectral_progress = None;
                let total = results.len();
                let mut suspect_count = 0usize;
                for (id, verdict, cutoff) in results {
                    if verdict == "lossy" || verdict == "suspect" {
                        suspect_count += 1;
                    }
                    let _ = self.db.save_spectral_result(&id, &verdict, cutoff);
                }
                self.reload_library_from_db();
                self.toast(format!(
                    "Spectral check complete: {total} lossless files audited, {suspect_count} suspect"
                ));
                cx.notify();
            }
        }

        // Check completed online lyrics fetch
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
                    self.toast("No online lyrics matched this track");
                }
                cx.notify();
            }
        }

        // Check completed Radio Browser station lookup
        if let Some(ref rx) = self.radio_rx {
            if let Ok(res) = rx.try_recv() {
                self.radio_rx = None;
                self.radio_loading = false;
                match res {
                    Ok(stations) => self.radio_stations = stations,
                    Err(e) => self.toast(format!("Radio lookup failed: {e}")),
                }
                cx.notify();
            }
        }

        // Check completed Online Search
        if let Some(ref rx) = self.online_search_rx {
            if let Ok(res) = rx.try_recv() {
                self.online_search_rx = None;
                self.online_searching = false;
                match res {
                    Ok(items) => {
                        self.toast(format!("Found {} online tracks", items.len()));
                        self.online_results = items;
                    }
                    Err(e) => self.toast(format!("Online search: {e}")),
                }
                cx.notify();
            }
        }

        // Check completed Online Stream resolution
        if let Some(ref rx) = self.online_stream_rx {
            if let Ok((title, res)) = rx.try_recv() {
                self.online_stream_rx = None;
                match res {
                    Ok((url, codec)) => {
                        let st = RadioStation {
                            id: format!("online:{title}"),
                            name: title.clone(),
                            stream_url: url,
                            homepage: None,
                            favicon: None,
                            country: "Online Stream".into(),
                            tags: codec.clone().unwrap_or_else(|| "STREAM".into()),
                            codec: codec.unwrap_or_else(|| "STREAM".into()),
                            bitrate: 0,
                        };
                        self.play_radio_station(st, cx);
                    }
                    Err(e) => self.toast(format!("Stream resolve failed: {e}")),
                }
                cx.notify();
            }
        }

        // Check completed Download job
        if let Some(ref rx) = self.download_rx {
            if let Ok((job_id, res)) = rx.try_recv() {
                self.download_rx = None;
                let mut should_scan = false;
                if let Some(job) = self.downloads.iter_mut().find(|j| j.id == job_id) {
                    match res {
                        Ok(path) => {
                            let label = path.to_string_lossy().into_owned();
                            job.status = DownloadStatus::Completed(label);
                            should_scan = true;
                        }
                        Err(e) => {
                            job.status = DownloadStatus::Failed(e);
                        }
                    }
                }
                if should_scan {
                    self.toast("Download complete — indexing into your library!");
                    self.start_background_scan(cx);
                }
                cx.notify();
            }
        }

        // Check completed Addon manifest install
        if let Some(ref rx) = self.addon_install_rx {
            if let Ok(res) = rx.try_recv() {
                self.addon_install_rx = None;
                match res {
                    Ok(addon) => {
                        let name = addon.name.clone();
                        self.settings.installed_addons.retain(|a| a.id != addon.id);
                        self.settings.installed_addons.push(addon);
                        self.save_settings();
                        self.toast(format!("Installed addon \"{name}\""));
                    }
                    Err(e) => self.toast(format!("Addon install failed: {e}")),
                }
                cx.notify();
            }
        }

        // Check completed UPnP / DLNA Cast scan
        if let Some(ref rx) = self.cast_scan_rx {
            if let Ok(res) = rx.try_recv() {
                self.cast_scan_rx = None;
                self.cast_scanning = false;
                match res {
                    Ok(devs) => {
                        self.toast(format!("Found {} UPnP / DLNA renderer(s) on LAN", devs.len()));
                        self.cast_devices = devs;
                    }
                    Err(e) => self.toast(format!("LAN scan failed: {e}")),
                }
                cx.notify();
            }
        }

        // Sync state with embedded Phone Remote HTTP server & process phone commands
        self.sync_remote_state();
        let remote_cmds = self
            .remote_server
            .as_ref()
            .map(|s| s.poll_commands())
            .unwrap_or_default();
        for cmd in remote_cmds {
            match cmd {
                RemoteCommand::Toggle => self.toggle_play_pause(cx),
                RemoteCommand::Play => self.audio.play(),
                RemoteCommand::Pause => self.audio.pause(),
                RemoteCommand::Next => self.play_next(true, cx),
                RemoteCommand::Previous => self.play_previous(cx),
                RemoteCommand::Seek { secs } => self.audio.seek(secs),
                RemoteCommand::Volume { volume } => {
                    self.audio.set_volume(volume);
                    self.snapshot = self.audio.snapshot();
                    self.save_settings();
                }
                RemoteCommand::ToggleShuffle => {
                    self.queue.toggle_shuffle();
                    self.save_settings();
                }
                RemoteCommand::CycleRepeat => {
                    self.queue.cycle_repeat();
                    self.save_settings();
                }
                RemoteCommand::PlayTrack { index } => {
                    if index < self.library.tracks.len() {
                        let all: Vec<usize> = (0..self.library.tracks.len()).collect();
                        self.play_list(all, index, cx);
                    }
                }
            }
            cx.notify();
        }

        // Sync opt-in Discord Rich Presence on status transitions
        if prev_status != self.snapshot.status {
            self.sync_discord();
        }

        // Refresh process RSS memory every 2 seconds
        if self.last_mem_refresh.elapsed() >= Duration::from_secs(2) {
            self.last_mem_refresh = Instant::now();
            self.telemetry.refresh_memory();
            if self.settings.discord_rpc_enabled && self.snapshot.status == PlaybackStatus::Playing
            {
                self.sync_discord();
            }
            cx.notify();
        } else if self.snapshot.status == PlaybackStatus::Playing
            || self.scan_progress.is_some()
            || self.spectral_progress.is_some()
            || self.online_searching
            || self.cast_scanning
        {
            cx.notify();
        }
    }

    pub fn reload_library_from_db(&mut self) {
        if let Ok(all_tracks) = self.db.load_tracks() {
            self.library = LibraryIndex::from_tracks(all_tracks);
            self.recompute_filtered_tracks();
            self.recap_report = build_recap(&self.play_history, &self.library, self.recap_period);
            self.sync_remote_library();
        }
        if let Ok(pls) = self.db.load_playlists() {
            self.playlists = pls;
        }
    }

    pub fn sync_discord(&mut self) {
        if !self.settings.discord_rpc_enabled {
            self.discord_rpc.clear();
            return;
        }
        let track = self.current_track().cloned();
        let st_name = self.active_station.as_ref().map(|s| s.name.clone());
        self.discord_rpc.update_activity(
            track.as_ref(),
            st_name.as_deref(),
            self.snapshot.status,
            self.snapshot.position_secs,
        );
    }

    pub fn sync_remote_library(&self) {
        let Some(ref srv) = self.remote_server else {
            return;
        };
        let list: Vec<RemoteTrackSummary> = self
            .library
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| RemoteTrackSummary {
                id: t.id.clone(),
                index: i,
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: t.album.clone(),
                duration_secs: t.duration_secs,
                quality: t.quality_tier.label().to_string(),
                file_path: t.file_path.clone(),
            })
            .collect();
        srv.update_library(list);
    }

    pub fn sync_remote_state(&self) {
        let Some(ref srv) = self.remote_server else {
            return;
        };
        let (title, artist, album, quality, artwork_path, track_id) =
            if let Some(ref st) = self.active_station {
                (
                    st.name.clone(),
                    st.country.clone(),
                    "Live Radio".into(),
                    "LIVE".into(),
                    None,
                    Some(st.id.clone()),
                )
            } else if let Some(t) = self.current_track() {
                (
                    t.title.clone(),
                    t.artist.clone(),
                    t.album.clone(),
                    t.quality_tier.label().to_string(),
                    t.artwork_path.clone(),
                    Some(t.id.clone()),
                )
            } else {
                (
                    "Ready to Play".into(),
                    "Lokal Desktop".into(),
                    String::new(),
                    "LOKAL".into(),
                    None,
                    None,
                )
            };
        srv.update_state(RemoteStateSnapshot {
            playing: self.snapshot.status == PlaybackStatus::Playing,
            is_live: self.active_station.is_some(),
            title,
            artist,
            album,
            quality,
            position_secs: self.snapshot.position_secs,
            duration_secs: self.effective_duration(),
            volume: self.snapshot.volume,
            shuffle: self.queue.shuffle,
            repeat: self.settings.repeat.clone(),
            artwork_path,
            track_id,
        });
    }

    pub fn toggle_remote_server(&mut self, cx: &mut Context<Self>) {
        if let Some(mut srv) = self.remote_server.take() {
            srv.stop();
            self.settings.remote_server_enabled = false;
            self.save_settings();
            self.toast("Phone Remote Server stopped");
        } else {
            match RemoteServer::start(self.settings.remote_port) {
                Ok(srv) => {
                    let url = srv.base_url();
                    self.remote_server = Some(srv);
                    self.settings.remote_server_enabled = true;
                    self.save_settings();
                    self.sync_remote_library();
                    self.sync_remote_state();
                    self.toast(format!("Phone Remote live at {url}"));
                }
                Err(e) => self.toast(format!("Could not start Phone Remote: {e}")),
            }
        }
        cx.notify();
    }

    pub fn scan_cast_devices(&mut self, cx: &mut Context<Self>) {
        if self.cast_scanning {
            return;
        }
        self.cast_scanning = true;
        let (tx, rx) = mpsc::channel();
        self.cast_scan_rx = Some(rx);
        std::thread::spawn(move || {
            let res = discover_upnp_renderers(1800).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        cx.notify();
    }

    pub fn cast_current_to_device(&mut self, device: CastDevice, cx: &mut Context<Self>) {
        let Some(track) = self.current_track().cloned() else {
            self.toast("Play or select a local track before casting");
            cx.notify();
            return;
        };
        if self.remote_server.is_none() {
            match RemoteServer::start(self.settings.remote_port) {
                Ok(srv) => {
                    self.remote_server = Some(srv);
                    self.sync_remote_library();
                }
                Err(e) => {
                    self.toast(format!("Need LAN media server for casting: {e}"));
                    cx.notify();
                    return;
                }
            }
        }
        let base = self.remote_server.as_ref().unwrap().base_url();
        let media_url = format!("{base}/api/stream/{}", track.id);
        match cast_url_to_renderer(&device, &media_url, &track.title, &track.artist) {
            Ok(()) => {
                self.audio.pause();
                self.active_cast_device = Some(device.clone());
                self.toast(format!("Casting \"{}\" to {}", track.title, device.name));
            }
            Err(e) => self.toast(format!("Cast failed: {e}")),
        }
        cx.notify();
    }

    pub fn stop_casting(&mut self, device: CastDevice, cx: &mut Context<Self>) {
        let _ = stop_renderer(&device);
        self.active_cast_device = None;
        self.toast(format!("Stopped casting on {}", device.name));
        cx.notify();
    }

    pub fn run_online_search(&mut self, cx: &mut Context<Self>) {
        let q = self.online_query.trim().to_string();
        if q.is_empty() || self.online_searching {
            return;
        }
        self.online_searching = true;
        let src = self.online_source;
        let addons = self.settings.installed_addons.clone();
        let (tx, rx) = mpsc::channel();
        self.online_search_rx = Some(rx);
        std::thread::spawn(move || {
            let res = search_online(&q, src, &addons).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        cx.notify();
    }

    pub fn stream_online_track(&mut self, track: OnlineTrack, cx: &mut Context<Self>) {
        let title = format!("{} — {}", track.title, track.artist);
        self.toast(format!("Resolving stream for {}…", track.title));
        let (tx, rx) = mpsc::channel();
        self.online_stream_rx = Some(rx);
        std::thread::spawn(move || {
            let res = resolve_stream_url(&track).map_err(|e| e.to_string());
            let _ = tx.send((title, res));
        });
        cx.notify();
    }

    fn download_destination_dir(&mut self) -> PathBuf {
        if let Some(first) = self.music_folders.first() {
            return first.clone();
        }
        let dir = self.db.paths.data_dir.join("downloads");
        let _ = std::fs::create_dir_all(&dir);
        self.music_folders.push(dir.clone());
        let _ = self.db.save_music_folders(&self.music_folders);
        dir
    }

    pub fn download_online_result(&mut self, track: OnlineTrack, cx: &mut Context<Self>) {
        let dest = self.download_destination_dir();
        let fmt = self.settings.download_format;
        let job_id = format!("dl-{}", chrono::Utc::now().timestamp_millis());
        self.downloads.insert(
            0,
            DownloadJob {
                id: job_id.clone(),
                title: format!("{} — {}", track.title, track.artist),
                source_label: track.source_label.clone(),
                status: DownloadStatus::Downloading,
            },
        );
        let toast_title = track.title.clone();
        let (tx, rx) = mpsc::channel();
        self.download_rx = Some(rx);
        std::thread::spawn(move || {
            let res = download_online_track(&track, &dest, fmt).map_err(|e| e.to_string());
            let _ = tx.send((job_id, res));
        });
        self.toast(format!("Downloading \"{toast_title}\"…"));
        cx.notify();
    }

    pub fn download_pasted_link(&mut self, cx: &mut Context<Self>) {
        let url = self.paste_link_url.trim().to_string();
        if !url.starts_with("http://") && !url.starts_with("https://") {
            self.toast("Paste a valid http:// or https:// URL first");
            cx.notify();
            return;
        }
        self.paste_link_url.clear();
        self.input_target = TextInputTarget::None;
        let dest = self.download_destination_dir();
        let fmt = self.settings.download_format;
        let job_id = format!("url-{}", chrono::Utc::now().timestamp_millis());
        self.downloads.insert(
            0,
            DownloadJob {
                id: job_id.clone(),
                title: url.clone(),
                source_label: format!("yt-dlp ({})", fmt.label()),
                status: DownloadStatus::Downloading,
            },
        );
        let (tx, rx) = mpsc::channel();
        self.download_rx = Some(rx);
        std::thread::spawn(move || {
            let res = download_url_ytdlp(&url, &dest, fmt).map_err(|e| e.to_string());
            let _ = tx.send((job_id, res));
        });
        self.toast("Downloading URL via yt-dlp…");
        cx.notify();
    }

    pub fn install_addon_from_input(&mut self, cx: &mut Context<Self>) {
        let raw = self.addon_manifest_input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        self.addon_manifest_input.clear();
        self.input_target = TextInputTarget::None;
        let (tx, rx) = mpsc::channel();
        self.addon_install_rx = Some(rx);
        std::thread::spawn(move || {
            let res = fetch_addon_manifest(&raw).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        self.toast("Fetching addon manifest…");
        cx.notify();
    }

    pub fn remove_addon(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.settings.installed_addons.len() {
            let removed = self.settings.installed_addons.remove(idx);
            self.save_settings();
            self.toast(format!("Removed addon \"{}\"", removed.name));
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
            NavPage::SmartPlaylist(kind) => Some(kind.evaluate(&self.library)),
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
            NavPage::GenreDetail(g_idx) => self
                .library
                .genres
                .get(*g_idx)
                .map(|g| g.track_indices.clone()),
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
        if page == NavPage::Recap {
            self.recap_report = build_recap(&self.play_history, &self.library, self.recap_period);
        }
        if page == NavPage::Radio && self.radio_stations.is_empty() && !self.radio_loading {
            self.load_radio_stations(cx);
        }
        self.page = page;
        self.fullscreen = FullscreenMode::None;
        self.recompute_filtered_tracks();
        cx.notify();
    }

    pub fn set_recap_period(&mut self, period: RecapPeriod, cx: &mut Context<Self>) {
        self.recap_period = period;
        self.recap_report = build_recap(&self.play_history, &self.library, period);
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

    pub fn queue_play_next(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let title = self
            .library
            .tracks
            .get(track_idx)
            .map(|t| t.title.clone())
            .unwrap_or_default();
        self.queue.push_next(track_idx);
        self.toast(format!("Queued next: {title}"));
        cx.notify();
    }

    pub fn shuffle_all(&mut self, cx: &mut Context<Self>) {
        if self.library.tracks.is_empty() {
            self.toast("Add a music folder or play the 24-bit Demo Track first");
            cx.notify();
            return;
        }
        let indices: Vec<usize> = (0..self.library.tracks.len()).collect();
        self.queue.shuffle = true;
        self.save_settings();
        if let Some(track_idx) = self.queue.set_queue(indices, 0) {
            self.start_track_index(track_idx, cx);
        }
    }

    pub fn play_radio_station(&mut self, station: RadioStation, cx: &mut Context<Self>) {
        self.current_track_index = None;
        self.current_lyrics = None;
        self.editing_tags = false;
        self.active_station = Some(station.clone());
        self.current_dominant = RgbColor {
            r: 88,
            g: 166,
            b: 255,
        };
        let codec = if station.codec.is_empty() {
            None
        } else {
            Some(station.codec.as_str())
        };
        match self.audio.load_and_play_url(&station.stream_url, codec) {
            Ok(()) => {
                self.snapshot = self.audio.snapshot();
                self.toast(format!("Live Radio: {}", station.name));
            }
            Err(e) => {
                self.active_station = None;
                self.toast(format!("Radio stream error: {e}"));
            }
        }
        cx.notify();
    }

    pub fn toggle_favorite_station(&mut self, station: RadioStation, cx: &mut Context<Self>) {
        if let Some(pos) = self
            .settings
            .favorite_stations
            .iter()
            .position(|s| s.id == station.id)
        {
            self.settings.favorite_stations.remove(pos);
            self.toast(format!("Removed {} from favorite stations", station.name));
        } else {
            let name = station.name.clone();
            self.settings.favorite_stations.insert(0, station);
            self.toast(format!("Saved {name} to favorite stations"));
        }
        self.save_settings();
        cx.notify();
    }

    pub fn load_radio_stations(&mut self, cx: &mut Context<Self>) {
        if self.radio_loading {
            return;
        }
        self.radio_loading = true;
        let query = self.radio_search.clone();
        let genre = self.radio_genre.clone();
        let (tx, rx) = mpsc::channel();
        self.radio_rx = Some(rx);
        std::thread::spawn(move || {
            let res = fetch_stations(&query, Some(&genre), 40).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        cx.notify();
    }

    pub fn start_track_index(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let Some(track) = self.library.tracks.get(track_idx).cloned() else {
            return;
        };
        self.active_station = None;
        self.editing_tags = false;
        self.show_add_to_playlist = false;
        self.scrobbled_current_track = false;
        self.current_track_index = Some(track_idx);
        self.current_dominant = track
            .artwork_path
            .as_deref()
            .map(|p| self.artwork.dominant_color(p))
            .unwrap_or(RgbColor::DEFAULT_ACCENT);

        // Apply ReplayGain if enabled
        self.audio.set_replaygain_db(None);

        // Load local/embedded/cached lyrics immediately
        let cached = self.db.get_cached_lyrics(&track.id).ok().flatten();
        self.current_lyrics = load_local_lyrics(&track, cached);
        self.lyrics_loading = false;
        self.lyrics_rx = None;

        if self.current_lyrics.is_none() && self.settings.auto_fetch_lyrics {
            self.request_online_lyrics(self.lyrics_provider, cx);
        }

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

                // Opt-in ListenBrainz Playing Now
                if self.settings.listenbrainz_enabled
                    && !self.settings.listenbrainz_token.trim().is_empty()
                {
                    let tok = self.settings.listenbrainz_token.clone();
                    let t_clone = track.clone();
                    std::thread::spawn(move || {
                        submit_listenbrainz(&tok, &t_clone, true);
                    });
                }
            }
            Err(e) => {
                self.toast(format!("Playback error: {e}"));
            }
        }
        cx.notify();
    }

    pub fn toggle_play_pause(&mut self, cx: &mut Context<Self>) {
        if self.current_track_index.is_none() && self.active_station.is_none() {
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
        if self.active_station.is_some() {
            return;
        }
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
            self.save_settings();
            cx.notify();
        }
    }

    pub fn set_playback_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        self.settings.playback_speed = speed;
        self.audio.set_speed(speed);
        self.snapshot = self.audio.snapshot();
        self.save_settings();
        cx.notify();
    }

    pub fn set_crossfade_secs(&mut self, secs: f32, cx: &mut Context<Self>) {
        self.settings.crossfade_secs = secs;
        self.audio.set_fade_secs(secs);
        self.save_settings();
        cx.notify();
    }

    pub fn eq_band_from_click(&mut self, band: usize, y: Pixels, cx: &mut Context<Self>) {
        if let Some(r) = ratio_from_y_inverted(&self.eq_band_bounds[band], y) {
            let db = (r * 24.0 - 12.0).clamp(-12.0, 12.0);
            let snapped = (db * 2.0).round() / 2.0;
            self.eq_gains[band] = snapped;
            self.eq_enabled = true;
            self.eq_preset = None;
            self.audio.set_eq(self.eq_enabled, self.eq_gains);
            self.save_settings();
            cx.notify();
        }
    }

    pub fn apply_eq_preset(&mut self, preset: EqPreset, cx: &mut Context<Self>) {
        self.eq_gains = preset.gains_db();
        self.eq_enabled = preset != EqPreset::Flat;
        self.eq_preset = Some(preset);
        self.audio.set_eq(self.eq_enabled, self.eq_gains);
        self.save_settings();
        cx.notify();
    }

    pub fn toggle_eq(&mut self, cx: &mut Context<Self>) {
        self.eq_enabled = !self.eq_enabled;
        self.audio.set_eq(self.eq_enabled, self.eq_gains);
        self.save_settings();
        cx.notify();
    }

    pub fn select_output_device(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        match self.audio.set_output_device(name.clone()) {
            Ok(()) => {
                self.settings.output_device = name.clone();
                self.save_settings();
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

    pub fn request_online_lyrics(&mut self, provider: LyricsProvider, cx: &mut Context<Self>) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        self.lyrics_provider = provider;
        self.lyrics_loading = true;
        let (tx, rx) = mpsc::channel();
        self.lyrics_rx = Some(rx);
        std::thread::spawn(move || {
            let res = fetch_online_lyrics(&track, provider);
            let _ = tx.send((track.id, res));
        });
        cx.notify();
    }

    pub fn import_lyrics_file(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Import .lrc or .ttml Lyrics")
            .add_filter("Lyrics", &["lrc", "ttml", "txt"])
            .pick_file()
        {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Some(doc) = parse_lyrics(&raw, "Imported File") {
                    let ltype = if doc.synced { "synced" } else { "plain" };
                    let _ = self
                        .db
                        .save_cached_lyrics(&track.id, ltype, &raw, "Imported File");
                    self.current_lyrics = Some(doc);
                    self.toast("Imported lyrics and saved to cache");
                } else {
                    self.toast("Could not parse lyrics file");
                }
            }
        }
        cx.notify();
    }

    pub fn begin_edit_tags(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.current_track().cloned() else {
            return;
        };
        self.editing_tags = true;
        self.tag_title = t.title;
        self.tag_artist = t.artist;
        self.tag_album = t.album;
        self.tag_genre = t.genre.unwrap_or_default();
        self.tag_year = t.year.map(|y| y.to_string()).unwrap_or_default();
        self.input_target = TextInputTarget::TagTitle;
        cx.notify();
    }

    pub fn save_edited_tags(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        let edit = TagEdit {
            title: self.tag_title.trim().to_string(),
            artist: self.tag_artist.trim().to_string(),
            album: self.tag_album.trim().to_string(),
            genre: {
                let g = self.tag_genre.trim();
                if g.is_empty() { None } else { Some(g.to_string()) }
            },
            year: self.tag_year.trim().parse::<i32>().ok(),
            track_num: track.track_num,
        };
        if edit.title.is_empty() || edit.artist.is_empty() {
            self.toast("Title and Artist cannot be empty");
            cx.notify();
            return;
        }
        let disk_res = write_audio_tags(std::path::Path::new(&track.file_path), &edit);
        let _ = self.db.update_track_metadata(&track.id, &edit);
        self.reload_library_from_db();
        self.editing_tags = false;
        self.input_target = TextInputTarget::None;
        match disk_res {
            Ok(()) => self.toast("Saved metadata tags to audio file and lokal.db"),
            Err(e) => self.toast(format!("Updated DB (disk tag write skipped: {e})")),
        }
        cx.notify();
    }

    pub fn start_spectral_audit(&mut self, cx: &mut Context<Self>) {
        if self.spectral_progress.is_some() {
            return;
        }
        let targets: Vec<(String, PathBuf)> = self
            .library
            .tracks
            .iter()
            .filter(|t| t.lossless && t.exists_on_disk())
            .map(|t| (t.id.clone(), PathBuf::from(&t.file_path)))
            .collect();
        if targets.is_empty() {
            self.toast("No local lossless files to audit");
            cx.notify();
            return;
        }
        let progress = Arc::new(SpectralAuditProgress::default());
        progress.total.store(targets.len(), Ordering::Relaxed);
        let prog_bg = Arc::clone(&progress);
        let (tx, rx) = mpsc::channel();
        self.spectral_progress = Some(progress);
        self.spectral_rx = Some(rx);

        std::thread::spawn(move || {
            let mut results = Vec::with_capacity(targets.len());
            for (id, path) in targets {
                if let Ok(rep) = analyze_file_spectrum(&path) {
                    if rep.verdict == "lossy" {
                        prog_bg.suspect.fetch_add(1, Ordering::Relaxed);
                    }
                    results.push((id, rep.verdict, rep.cutoff_hz));
                }
                prog_bg.checked.fetch_add(1, Ordering::Relaxed);
            }
            prog_bg.done.store(true, Ordering::Release);
            let _ = tx.send(results);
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
                if self.settings.watch_folders {
                    self.watcher.watch_folders(&self.music_folders);
                }
            }
            self.start_background_scan(cx);
        }
    }

    pub fn remove_music_folder(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.music_folders.len() {
            self.music_folders.remove(idx);
            let _ = self.db.save_music_folders(&self.music_folders);
            if self.settings.watch_folders {
                self.watcher.watch_folders(&self.music_folders);
            }
            cx.notify();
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

    pub fn add_current_track_to_playlist(&mut self, playlist_id: &str, cx: &mut Context<Self>) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        if self.db.add_track_to_playlist(playlist_id, &track.id).is_ok() {
            if let Some(pl) = self.playlists.iter_mut().find(|p| p.id == playlist_id) {
                pl.track_ids.push(track.id);
                let pl_name = pl.name.clone();
                self.toast(format!("Added \"{}\" to {}", track.title, pl_name));
            }
            self.show_add_to_playlist = false;
            if self.page == NavPage::Playlist(playlist_id.to_string()) {
                self.recompute_filtered_tracks();
            }
        }
        cx.notify();
    }

    pub fn remove_track_from_active_playlist(&mut self, track_id: &str, cx: &mut Context<Self>) {
        let NavPage::Playlist(ref pl_id) = self.page else {
            return;
        };
        let pl_id = pl_id.clone();
        if self.db.remove_track_from_playlist(&pl_id, track_id).is_ok() {
            if let Some(pl) = self.playlists.iter_mut().find(|p| p.id == pl_id) {
                pl.track_ids.retain(|id| id != track_id);
            }
            self.recompute_filtered_tracks();
            self.toast("Removed track from playlist");
        }
        cx.notify();
    }

    pub fn delete_active_playlist(&mut self, cx: &mut Context<Self>) {
        let NavPage::Playlist(ref pl_id) = self.page else {
            return;
        };
        let pl_id = pl_id.clone();
        if self.db.delete_playlist(&pl_id).is_ok() {
            self.playlists.retain(|p| p.id != pl_id);
            self.toast("Playlist deleted");
            self.navigate(NavPage::Library, cx);
        }
    }

    pub fn export_active_playlist_m3u8(&mut self, cx: &mut Context<Self>) {
        let pl_name = match &self.page {
            NavPage::Playlist(id) => self
                .playlists
                .iter()
                .find(|p| &p.id == id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Lokal Playlist".into()),
            NavPage::Liked => "Liked Songs".into(),
            NavPage::SmartPlaylist(k) => k.title().into(),
            _ => "Lokal Selection".into(),
        };
        let default_file = format!("{}.m3u8", pl_name.replace(['/', '\\', ':'], "_"));
        if let Some(dest) = rfd::FileDialog::new()
            .set_title("Export Playlist as M3U8")
            .set_file_name(&default_file)
            .add_filter("M3U8 Playlist", &["m3u8", "m3u"])
            .save_file()
        {
            let refs: Vec<&Track> = self
                .filtered_tracks
                .iter()
                .filter_map(|&i| self.library.tracks.get(i))
                .collect();
            match export_m3u8(&dest, &pl_name, &refs) {
                Ok(n) => self.toast(format!("Exported {n} tracks to {}", dest.display())),
                Err(e) => self.toast(format!("Export failed: {e}")),
            }
        }
        cx.notify();
    }

    pub fn import_m3u_playlist(&mut self, cx: &mut Context<Self>) {
        if let Some(src) = rfd::FileDialog::new()
            .set_title("Import M3U / M3U8 Playlist")
            .add_filter("Playlists", &["m3u8", "m3u"])
            .pick_file()
        {
            match import_m3u_matching(&src, &self.library) {
                Ok((name, matched_ids)) => {
                    if matched_ids.is_empty() {
                        self.toast("No library tracks matched paths in that M3U file");
                    } else if let Ok(mut pl) = self.db.create_playlist(&name) {
                        for tid in &matched_ids {
                            let _ = self.db.add_track_to_playlist(&pl.id, tid);
                        }
                        pl.track_ids = matched_ids.clone();
                        let id = pl.id.clone();
                        self.playlists.insert(0, pl);
                        self.toast(format!(
                            "Imported \"{name}\" ({} matched tracks)",
                            matched_ids.len()
                        ));
                        self.navigate(NavPage::Playlist(id), cx);
                        return;
                    }
                }
                Err(e) => self.toast(format!("M3U import failed: {e}")),
            }
        }
        cx.notify();
    }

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
        let demo_lrc = "[ti:Afterglow Engine Demo]\n[ar:Lokal Native Rust]\n[00:00.50]<00:00.50>Welcome <00:01.20>to <00:01.60>Lokal <00:02.20>Rust <00:02.90>1.0\n[00:04.50]<00:04.50>Native <00:05.10>Symphonia <00:05.90>decoding <00:06.70>at <00:07.10>24-bit / 48 kHz\n[00:08.50]<00:08.50>GPU-accelerated <00:09.60>GPUI <00:10.30>interface <00:11.00>with <00:11.40>zero <00:11.90>Chromium\n[00:13.00]<00:13.00>Try <00:13.50>the <00:13.90>10-band <00:14.60>EQ, <00:15.20>Spectral <00:15.80>Audit, <00:16.40>Radio, <00:17.00>and <00:17.40>Recap\n[00:18.00]<00:18.00>Press <00:18.60>F <00:19.00>Player, <00:19.80>L <00:20.20>Lyrics, <00:21.00>or <00:21.40>V <00:21.90>Visualizer\n";
        let _ = std::fs::write(&lrc_path, demo_lrc);

        if !self.music_folders.contains(&demo_dir) {
            self.music_folders.push(demo_dir.clone());
            let _ = self.db.save_music_folders(&self.music_folders);
        }

        let existing = self.db.existing_mtimes().unwrap_or_default();
        if let Ok(res) = scan_folders(&[demo_dir], &self.db.paths.artwork_dir, &existing, None) {
            if !res.scanned.is_empty() {
                let _ = self.db.upsert_scanned_tracks(&res.scanned);
            }
        }
        self.reload_library_from_db();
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
            self.toast("Playing 24-bit / 48 kHz demo track with word-synced lyrics!");
        }
        cx.notify();
    }

    pub fn commit_new_playlist(&mut self, cx: &mut Context<Self>) {
        let name = self.new_playlist_name.trim().to_string();
        self.input_target = TextInputTarget::None;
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
        if self.active_station.is_some() {
            return 0.0;
        }
        if self.snapshot.duration_secs > 0.1 {
            self.snapshot.duration_secs
        } else {
            self.current_track()
                .map(|t| t.duration_secs)
                .unwrap_or(0.0)
        }
    }

    fn active_text_buffer_mut(&mut self) -> Option<&mut String> {
        match self.input_target {
            TextInputTarget::None => None,
            TextInputTarget::GlobalSearch => Some(&mut self.search_query),
            TextInputTarget::NewPlaylist => Some(&mut self.new_playlist_name),
            TextInputTarget::RadioSearch => Some(&mut self.radio_search),
            TextInputTarget::OnlineSearch => Some(&mut self.online_query),
            TextInputTarget::PasteLink => Some(&mut self.paste_link_url),
            TextInputTarget::AddonManifestUrl => Some(&mut self.addon_manifest_input),
            TextInputTarget::ListenBrainzToken => Some(&mut self.settings.listenbrainz_token),
            TextInputTarget::TagTitle => Some(&mut self.tag_title),
            TextInputTarget::TagArtist => Some(&mut self.tag_artist),
            TextInputTarget::TagAlbum => Some(&mut self.tag_album),
            TextInputTarget::TagGenre => Some(&mut self.tag_genre),
            TextInputTarget::TagYear => Some(&mut self.tag_year),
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

        // Ctrl+K / Cmd+K always focuses global search
        if (mods.control || mods.platform) && key == "k" {
            self.input_target = TextInputTarget::GlobalSearch;
            if matches!(
                self.page,
                NavPage::Home | NavPage::EngineEq | NavPage::AudioQuality | NavPage::Settings | NavPage::Recap
            ) {
                self.page = NavPage::Library;
                self.recompute_filtered_tracks();
            }
            cx.notify();
            return;
        }

        // Active text input handling
        if self.input_target != TextInputTarget::None {
            let target = self.input_target;
            match key {
                "escape" => {
                    if target == TextInputTarget::NewPlaylist {
                        self.new_playlist_name.clear();
                    }
                    self.input_target = TextInputTarget::None;
                    cx.notify();
                }
                "tab" if matches!(
                    target,
                    TextInputTarget::TagTitle
                        | TextInputTarget::TagArtist
                        | TextInputTarget::TagAlbum
                        | TextInputTarget::TagGenre
                        | TextInputTarget::TagYear
                ) =>
                {
                    self.input_target = match target {
                        TextInputTarget::TagTitle => TextInputTarget::TagArtist,
                        TextInputTarget::TagArtist => TextInputTarget::TagAlbum,
                        TextInputTarget::TagAlbum => TextInputTarget::TagGenre,
                        TextInputTarget::TagGenre => TextInputTarget::TagYear,
                        _ => TextInputTarget::TagTitle,
                    };
                    cx.notify();
                }
                "enter" => match target {
                    TextInputTarget::NewPlaylist => self.commit_new_playlist(cx),
                    TextInputTarget::RadioSearch => {
                        self.input_target = TextInputTarget::None;
                        self.radio_show_favorites = false;
                        self.load_radio_stations(cx);
                    }
                    TextInputTarget::OnlineSearch => {
                        self.input_target = TextInputTarget::None;
                        self.run_online_search(cx);
                    }
                    TextInputTarget::PasteLink => self.download_pasted_link(cx),
                    TextInputTarget::AddonManifestUrl => self.install_addon_from_input(cx),
                    TextInputTarget::ListenBrainzToken => {
                        self.input_target = TextInputTarget::None;
                        self.save_settings();
                        self.toast("ListenBrainz token saved");
                        cx.notify();
                    }
                    TextInputTarget::TagTitle
                    | TextInputTarget::TagArtist
                    | TextInputTarget::TagAlbum
                    | TextInputTarget::TagGenre
                    | TextInputTarget::TagYear => self.save_edited_tags(cx),
                    TextInputTarget::GlobalSearch => {
                        self.input_target = TextInputTarget::None;
                        if !matches!(
                            self.page,
                            NavPage::Library | NavPage::Liked | NavPage::Playlist(_) | NavPage::SmartPlaylist(_)
                        ) {
                            self.page = NavPage::Library;
                            self.recompute_filtered_tracks();
                        }
                        cx.notify();
                    }
                    TextInputTarget::None => {}
                },
                "backspace" => {
                    if let Some(buf) = self.active_text_buffer_mut() {
                        if mods.control || mods.platform {
                            buf.clear();
                        } else {
                            buf.pop();
                        }
                    }
                    if target == TextInputTarget::GlobalSearch {
                        self.recompute_filtered_tracks();
                    }
                    cx.notify();
                }
                "v" if mods.control || mods.platform => {
                    if let Some(clip) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let clean: String = clip.chars().filter(|c| !c.is_control()).collect();
                        if let Some(buf) = self.active_text_buffer_mut() {
                            buf.push_str(&clean);
                        }
                        if target == TextInputTarget::GlobalSearch {
                            self.recompute_filtered_tracks();
                        }
                        cx.notify();
                    }
                }
                _ => {
                    if !mods.control && !mods.platform {
                        if let Some(ref ch) = event.keystroke.key_char {
                            if !ch.chars().any(|c| c.is_control()) {
                                if let Some(buf) = self.active_text_buffer_mut() {
                                    buf.push_str(ch);
                                }
                                if target == TextInputTarget::GlobalSearch {
                                    if matches!(self.page, NavPage::Home) {
                                        self.page = NavPage::Library;
                                    }
                                    self.recompute_filtered_tracks();
                                }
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
                self.input_target = TextInputTarget::GlobalSearch;
                cx.notify();
            }
            "escape" => {
                if self.fullscreen != FullscreenMode::None {
                    self.fullscreen = FullscreenMode::None;
                    cx.notify();
                } else if self.editing_tags {
                    self.editing_tags = false;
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
                self.save_settings();
                cx.notify();
            }
            "down" => {
                self.audio.set_volume((self.snapshot.volume - 0.05).max(0.0));
                self.snapshot = self.audio.snapshot();
                self.save_settings();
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
            "v" => {
                self.fullscreen = if self.fullscreen == FullscreenMode::Visualizer {
                    FullscreenMode::None
                } else {
                    FullscreenMode::Visualizer
                };
                cx.notify();
            }
            "s" => {
                self.queue.toggle_shuffle();
                self.save_settings();
                cx.notify();
            }
            "r" => {
                self.queue.cycle_repeat();
                self.save_settings();
                cx.notify();
            }
            "i" => {
                self.inspector_open = !self.inspector_open;
                self.save_settings();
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
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * channels as u32 * bytes_per_sample).to_le_bytes());
    out.extend_from_slice(&(channels * (bits_per_sample / 8)).to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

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
