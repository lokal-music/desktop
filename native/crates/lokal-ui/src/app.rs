use crate::theme::{AccentOverride, ThemeKind, ThemePalette};
use crate::widgets::{invalidate_artwork_cache, ratio_from_x, ratio_from_y_inverted};
use gpui::{
    Bounds, ClipboardItem, Context, FocusHandle, Image, ImageFormat, IntoElement, KeyDownEvent,
    Pixels, Point, Render, ScrollHandle, UniformListScrollHandle, Window,
};
use lokal_core::artwork::ArtworkPipeline;
use lokal_core::audio::{AudioDeviceInfo, AudioEngine, AudioSnapshot, read_replaygain_db};
use lokal_core::cast::{CastDevice, cast_url_to_renderer, discover_upnp_renderers, stop_renderer};
use lokal_core::db::{LokalDb, LokalPaths};
use lokal_core::discord::DiscordRpc;
use lokal_core::dsp::EqPreset;
use lokal_core::library::{LibraryIndex, QualityFilter, SortOrder};
use lokal_core::lyrics::{
    LyricsProvider, active_line_index, fetch_online_lyrics, load_local_lyrics, parse_lyrics,
};
use lokal_core::media_keys::{MediaCommand, OsMediaControls};
use lokal_core::model::{LyricsDocument, PlaybackStatus, Playlist, RgbColor, Track};
use lokal_core::online::{
    DownloadJob, DownloadStatus, InstalledAddon, OnlineSource, OnlineTrack, download_online_track,
    download_url_ytdlp, fetch_addon_manifest, resolve_stream_url, search_online, ytdlp_available,
};
use lokal_core::playlists::{SmartPlaylistKind, export_m3u8, import_m3u_matching};
use lokal_core::queue::{PlayQueue, ShuffleContext};
use lokal_core::radio::{RADIO_GENRES, fetch_stations};
use lokal_core::recap::{PlayHistoryRow, RecapPeriod, RecapReport, build_recap};
use lokal_core::remote_server::{
    RemoteAlbumSummary, RemoteArtistSummary, RemoteCommand, RemoteConfig, RemoteLyricLine,
    RemoteLyricsSnapshot, RemoteOutputInfo, RemotePlaylistSummary, RemoteQueueItem,
    RemoteQueueSnapshot, RemoteServer, RemoteStateSnapshot, RemoteTrackSummary, RemoteUpnpInfo,
};
use lokal_core::scanner::{ScanProgress, ScanResult, scan_folders};
use lokal_core::scrobble::submit_listenbrainz;
use lokal_core::settings::{AppSettings, RadioStation, generate_pairing_pin};
use lokal_core::spectral::analyze_file_spectrum;
use lokal_core::tagger::{TagEdit, write_audio_tags};
use lokal_core::telemetry::RuntimeTelemetry;
use lokal_core::watcher::LibraryWatcher;
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

include!(concat!(env!("OUT_DIR"), "/embedded_icon.rs"));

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
    Discovery,
    Flow,
    Releases,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    AudioPlayback,
    LibraryDownloads,
    LinkRemote,
    Addons,
    Integrations,
    DataAbout,
}

impl SettingsTab {
    pub const ALL: [(&'static str, Self); 7] = [
        ("Appearance", Self::Appearance),
        ("Audio & Playback", Self::AudioPlayback),
        ("Library & Downloads", Self::LibraryDownloads),
        ("Link & Remote", Self::LinkRemote),
        ("Addons", Self::Addons),
        ("Integrations", Self::Integrations),
        ("Data & About", Self::DataAbout),
    ];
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
    Anomaly,
    Lightning,
    MilkDrop,
    OrbitalPulse,
    PrismMatrix,
}

impl VisualizerStyle {
    pub const ALL: [Self; 7] = [
        Self::SpectrumBars,
        Self::MirroredWaves,
        Self::Anomaly,
        Self::Lightning,
        Self::MilkDrop,
        Self::OrbitalPulse,
        Self::PrismMatrix,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SpectrumBars => "Spectrum",
            Self::MirroredWaves => "Waves",
            Self::Anomaly => "Anomaly",
            Self::Lightning => "Lightning",
            Self::MilkDrop => "MilkDrop",
            Self::OrbitalPulse => "Orbital",
            Self::PrismMatrix => "Prism LED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextInputTarget {
    None,
    GlobalSearch,
    SettingsSearch,
    RemoteDeviceName,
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
    AutoEqSearch,
    PlaylistFilter,
    SpotifyCookie,
    LastFmUser,
    LastFmKey,
    ListenBrainzUser,
    YtmCookies,
    SlskdUrl,
    SlskdKey,
    KouzuKey,
    MonochromeUrl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtendedOnlineTab {
    Standard,
    Soulseek,
    Kouzu,
    Monochrome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistReleaseFilter {
    All,
    Albums,
    SinglesEps,
}

#[derive(Debug, Default)]
pub struct BatchScanProgress {
    pub total: AtomicUsize,
    pub checked: AtomicUsize,
    pub found: AtomicUsize,
    pub done: AtomicBool,
}

#[derive(Debug, Clone)]
pub struct TrackContextMenu {
    pub track_idx: usize,
    pub row_pos: Option<usize>,
    pub x: f32,
    pub y: f32,
    pub confirm_delete: bool,
}

#[derive(Debug, Clone)]
pub enum DownloadRetryKind {
    Online(OnlineTrack),
    Url(String),
}

#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    pub title: String,
    pub artist: String,
    pub count: usize,
}

#[derive(Debug, Default)]
pub struct SpectralAuditProgress {
    pub total: AtomicUsize,
    pub checked: AtomicUsize,
    pub suspect: AtomicUsize,
    pub done: AtomicBool,
}

#[derive(Debug, Default)]
pub struct BatchLyricsProgress {
    pub total: AtomicUsize,
    pub checked: AtomicUsize,
    pub fetched: AtomicUsize,
    pub done: AtomicBool,
}

enum CastActionResult {
    Started { device: CastDevice, title: String },
    Stopped { device_name: String },
    Error(String),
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
    remote_device_id: String,
    pub watcher: LibraryWatcher,
    pub telemetry: RuntimeTelemetry,
    pub music_folders: Vec<PathBuf>,
    pub output_devices: Vec<AudioDeviceInfo>,

    pub page: NavPage,
    pub home_tab: HomeTab,
    pub settings_tab: SettingsTab,
    pub settings_search: String,
    pub inspector_open: bool,
    pub inspector_tab: InspectorTab,
    pub fullscreen: FullscreenMode,
    pub visualizer_style: VisualizerStyle,
    pub theme: ThemeKind,

    pub input_target: TextInputTarget,
    pub text_selected_all: bool,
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
    pub insp_lyrics_scroll: ScrollHandle,
    pub fs_lyrics_scroll: ScrollHandle,
    last_scrolled_lyric_line: Option<usize>,
    scrobbled_current_track: bool,

    pub eq_enabled: bool,
    pub eq_gains: [f32; 10],
    pub eq_preset: Option<EqPreset>,

    pub new_playlist_name: String,
    pub show_add_to_playlist: bool,
    pub confirm_delete_playlist_id: Option<String>,

    // Floating overlays
    pub context_menu: Option<TrackContextMenu>,
    pub show_devices_popover: bool,
    pub show_downloads_popover: bool,
    pub show_pipeline_modal: bool,
    pub show_autoeq_modal: bool,
    pub show_search_history: bool,
    pub autoeq_search: String,
    pub sidebar_more_open: bool,
    pub playlist_filter_query: String,

    // Navigation history
    pub nav_back: Vec<NavPage>,
    pub nav_forward: Vec<NavPage>,

    // Smooth animation state (60fps dominant backdrop lerp, marquee, Flow orb, LikeBurst)
    pub displayed_dominant: RgbColor,
    pub anim_clock: f32,
    pub like_burst_at: Option<Instant>,

    // 3D Cover Flow state
    pub cover_flow_picks: Vec<usize>,
    pub cover_flow_pos: f32,
    pub cover_flow_target: Option<f32>,
    pub cover_flow_velocity: f32,
    pub cover_flow_flipped: bool,
    pub cover_flow_drag_last_x: Option<f32>,
    pub cover_flow_drag_total: f32,
    pub cover_flow_last_tick: Option<Instant>,
    pub cover_flow_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,

    // Flow mood engine state
    pub flow_active: bool,
    pub flow_preview_indices: Vec<usize>,

    // Track Waveform seekbar state
    pub active_waveform_peaks: Vec<f32>,
    waveform_rx: Option<Receiver<(String, Vec<f32>)>>,

    // Multi-select track list state
    pub selected_track_indices: std::collections::HashSet<usize>,
    pub last_selected_row: Option<usize>,

    // 120Hz liquid droplet lyric break physics
    pub break_dots: lokal_core::lyrics_physics::BreakDotsModel,

    // Sleep Timer
    pub sleep_timer_end: Option<Instant>,

    // Inline Tag Editor state (works for ANY track!)
    pub editing_tags: bool,
    pub editing_tags_track_idx: Option<usize>,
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

    // Online Search, Addons & Persistent Concurrent Downloader state
    pub ytdlp_installed: bool,
    pub online_source: OnlineSource,
    pub online_query: String,
    pub online_results: Vec<OnlineTrack>,
    pub online_searching: bool,
    pub paste_link_url: String,
    pub addon_manifest_input: String,
    pub downloads: Vec<DownloadJob>,
    download_retries: HashMap<String, DownloadRetryKind>,
    online_search_rx: Option<Receiver<Result<Vec<OnlineTrack>, String>>>,
    online_stream_rx: Option<Receiver<(String, Result<(String, Option<String>), String>)>>,
    download_tx: Sender<(String, Result<PathBuf, String>)>,
    download_rx: Receiver<(String, Result<PathBuf, String>)>,
    addon_install_rx: Option<Receiver<Result<InstalledAddon, String>>>,

    // UPnP / DLNA Cast state (async background casting)
    pub cast_devices: Vec<CastDevice>,
    pub cast_scanning: bool,
    pub active_cast_device: Option<CastDevice>,
    cast_scan_rx: Option<Receiver<Result<Vec<CastDevice>, String>>>,
    cast_action_tx: Sender<CastActionResult>,
    cast_action_rx: Receiver<CastActionResult>,

    // Background Scan, Spectral Audit, Batch Lyrics, Duplicate Finder
    pub scan_progress: Option<Arc<ScanProgress>>,
    scan_rx: Option<Receiver<ScanResult>>,
    pub spectral_progress: Option<Arc<SpectralAuditProgress>>,
    spectral_rx: Option<Receiver<Vec<(String, String, Option<u32>)>>>,
    pub batch_lyrics_progress: Option<Arc<BatchLyricsProgress>>,
    batch_lyrics_rx: Option<Receiver<(usize, usize)>>,
    pub duplicate_groups: Vec<DuplicateGroup>,
    pub duplicate_scan_ran: bool,

    // Wave 3-5 Desktop Parity State
    pub active_canvas_url: Option<String>,
    canvas_rx: Option<Receiver<(String, Option<String>)>>,
    pub active_music_video: Option<lokal_core::music_video::MusicVideoMatch>,
    video_rx: Option<Receiver<(String, Option<lokal_core::music_video::MusicVideoMatch>)>>,
    pub fs_last_activity: Instant,
    pub fs_split_lyrics: bool,
    pub discovery_provider: lokal_core::discovery::DiscoveryProvider,
    pub discovery_feed: Option<lokal_core::discovery::DiscoveryFeed>,
    pub discovery_loading: bool,
    discovery_rx: Option<Receiver<(lokal_core::discovery::DiscoveryProvider, lokal_core::discovery::DiscoveryFeed)>>,
    pub library_folders_mode: bool,
    pub library_folder_prefix: String,
    pub online_artist_page: Option<lokal_core::catalogue::OnlineArtistPage>,
    pub online_album_page: Option<lokal_core::catalogue::OnlineAlbumPage>,
    pub catalogue_loading: bool,
    pub artist_release_filter: ArtistReleaseFilter,
    catalogue_artist_rx: Option<Receiver<Result<lokal_core::catalogue::OnlineArtistPage, String>>>,
    catalogue_album_rx: Option<Receiver<Result<lokal_core::catalogue::OnlineAlbumPage, String>>>,
    pub batch_canvas_progress: Option<Arc<BatchScanProgress>>,
    batch_canvas_rx: Option<Receiver<(usize, usize)>>,
    pub batch_video_progress: Option<Arc<BatchScanProgress>>,
    batch_video_rx: Option<Receiver<(usize, usize)>>,
    pub db_backups: Vec<(PathBuf, u64)>,
    pub confirm_restore_backup: Option<PathBuf>,
    pub ext_online_tab: ExtendedOnlineTab,
    pub soulseek_results: Vec<lokal_core::soulseek::SlskdFileResult>,
    pub monochrome_results: Vec<lokal_core::monochrome::MonochromeTrack>,
    pub ext_online_loading: bool,
    soulseek_rx: Option<Receiver<Result<Vec<lokal_core::soulseek::SlskdFileResult>, String>>>,
    slskd_test_rx: Option<Receiver<Result<bool, String>>>,
    monochrome_rx: Option<Receiver<Result<Vec<lokal_core::monochrome::MonochromeTrack>, String>>>,
    pub show_recap_story: bool,
    pub show_selection_playlist_picker: bool,

    pub status_toast: Option<(String, Instant)>,
    pub logo_image: Arc<Image>,

    // Slider bounds + drag tracking
    pub seek_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub vol_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub fs_seek_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub fs_vol_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub eq_band_bounds: [Rc<Cell<Option<Bounds<Pixels>>>>; 10],
    pub dragging_seek: Option<bool>,
    pub dragging_volume: Option<bool>,
    pub dragging_eq_band: Option<usize>,

    last_mem_refresh: Instant,
}

fn add_music_folder_once(music_folders: &mut Vec<PathBuf>, folder: PathBuf) -> bool {
    if music_folders.contains(&folder) {
        return false;
    }

    music_folders.push(folder);
    true
}

#[cfg(test)]
mod file_picker_tests {
    use super::*;

    #[test]
    fn selected_music_folder_is_added_once() {
        let folder = PathBuf::from("music");
        let mut folders = Vec::new();

        assert!(add_music_folder_once(&mut folders, folder.clone()));
        assert!(!add_music_folder_once(&mut folders, folder.clone()));
        assert_eq!(folders, vec![folder]);
    }
}

impl LokalApp {
    pub fn new(mut payload: StartupPayload, window: &mut Window, cx: &mut Context<Self>) -> Self {
        payload.telemetry.window_open_ms =
            payload.telemetry.process_start.elapsed().as_secs_f64() * 1000.0;

        let thumb_dir = payload.db.paths.thumb_cache_dir.clone();
        let library = LibraryIndex::from_tracks(payload.tracks);
        let mut audio = AudioEngine::new();
        let output_devices = AudioEngine::list_output_devices();

        // Restore saved output device if it is still connected
        if let Some(ref wanted_dev) = payload.settings.output_device {
            if output_devices.iter().any(|d| &d.name == wanted_dev) {
                let _ = audio.set_output_device(Some(wanted_dev.clone()));
            }
        }

        audio.set_volume(payload.settings.volume);
        audio.set_speed(payload.settings.playback_speed);
        audio.set_fade_secs(payload.settings.crossfade_secs);
        audio.set_eq(payload.settings.eq_enabled, payload.settings.eq_gains);
        audio.set_autoeq_profile(payload.settings.autoeq_profile_id.clone());
        let snapshot = audio.snapshot();

        let mut queue = PlayQueue::new();
        queue.shuffle = payload.settings.shuffle;
        queue.repeat = payload.settings.repeat_mode();

        let mut watcher = LibraryWatcher::new();
        if payload.settings.watch_folders {
            watcher.watch_folders(&payload.music_folders);
        }

        let remote_device_id = format!("lokal-desktop-{}", uuid::Uuid::new_v4());
        let remote_cfg = RemoteConfig {
            device_id: remote_device_id.clone(),
            device_name: payload.settings.remote_device_name.clone(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            require_pin: payload.settings.remote_require_pin,
            pin: payload.settings.remote_pin.clone(),
        };
        let remote_server = if payload.settings.remote_server_enabled {
            RemoteServer::start_with_config(payload.settings.remote_port, remote_cfg).ok()
        } else {
            None
        };

        let theme = ThemeKind::from_key(&payload.settings.theme);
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
        let (download_tx, download_rx) = mpsc::channel();
        let (cast_action_tx, cast_action_rx) = mpsc::channel();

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
            remote_device_id,
            watcher,
            telemetry: payload.telemetry,
            music_folders: payload.music_folders,
            output_devices,

            page: NavPage::Home,
            home_tab: HomeTab::Overview,
            settings_tab: SettingsTab::Appearance,
            settings_search: String::new(),
            inspector_open,
            inspector_tab: InspectorTab::Details,
            fullscreen: FullscreenMode::None,
            visualizer_style: VisualizerStyle::SpectrumBars,
            theme,

            input_target: TextInputTarget::None,
            text_selected_all: false,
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
            insp_lyrics_scroll: ScrollHandle::new(),
            fs_lyrics_scroll: ScrollHandle::new(),
            last_scrolled_lyric_line: None,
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
            confirm_delete_playlist_id: None,
            context_menu: None,
            show_devices_popover: false,
            show_downloads_popover: false,
            show_pipeline_modal: false,
            show_autoeq_modal: false,
            show_search_history: false,
            autoeq_search: String::new(),
            sidebar_more_open: false,
            playlist_filter_query: String::new(),
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            displayed_dominant: RgbColor::DEFAULT_ACCENT,
            anim_clock: 0.0,
            like_burst_at: None,
            cover_flow_picks: Vec::new(),
            cover_flow_pos: 0.0,
            cover_flow_target: None,
            cover_flow_velocity: 0.0,
            cover_flow_flipped: false,
            cover_flow_drag_last_x: None,
            cover_flow_drag_total: 0.0,
            cover_flow_last_tick: None,
            cover_flow_bounds: Rc::new(Cell::new(None)),
            flow_active: false,
            flow_preview_indices: Vec::new(),
            active_waveform_peaks: Vec::new(),
            waveform_rx: None,
            selected_track_indices: std::collections::HashSet::new(),
            last_selected_row: None,
            break_dots: lokal_core::lyrics_physics::BreakDotsModel::new(),
            sleep_timer_end: None,

            editing_tags: false,
            editing_tags_track_idx: None,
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
            download_retries: HashMap::new(),
            online_search_rx: None,
            online_stream_rx: None,
            download_tx,
            download_rx,
            addon_install_rx: None,

            cast_devices: Vec::new(),
            cast_scanning: false,
            active_cast_device: None,
            cast_scan_rx: None,
            cast_action_tx,
            cast_action_rx,

            scan_progress: None,
            scan_rx: None,
            spectral_progress: None,
            spectral_rx: None,
            batch_lyrics_progress: None,
            batch_lyrics_rx: None,
            duplicate_groups: Vec::new(),
            duplicate_scan_ran: false,

            active_canvas_url: None,
            canvas_rx: None,
            active_music_video: None,
            video_rx: None,
            fs_last_activity: Instant::now(),
            fs_split_lyrics: false,
            discovery_provider: lokal_core::discovery::DiscoveryProvider::ListenBrainz,
            discovery_feed: None,
            discovery_loading: false,
            discovery_rx: None,
            library_folders_mode: false,
            library_folder_prefix: String::new(),
            online_artist_page: None,
            online_album_page: None,
            catalogue_loading: false,
            artist_release_filter: ArtistReleaseFilter::All,
            catalogue_artist_rx: None,
            catalogue_album_rx: None,
            batch_canvas_progress: None,
            batch_canvas_rx: None,
            batch_video_progress: None,
            batch_video_rx: None,
            db_backups: Vec::new(),
            confirm_restore_backup: None,
            ext_online_tab: ExtendedOnlineTab::Standard,
            soulseek_results: Vec::new(),
            monochrome_results: Vec::new(),
            ext_online_loading: false,
            soulseek_rx: None,
            slskd_test_rx: None,
            monochrome_rx: None,
            show_recap_story: false,
            show_selection_playlist_picker: false,

            status_toast: None,
            logo_image,

            seek_bounds: Rc::new(Cell::new(None)),
            vol_bounds: Rc::new(Cell::new(None)),
            fs_seek_bounds: Rc::new(Cell::new(None)),
            fs_vol_bounds: Rc::new(Cell::new(None)),
            eq_band_bounds: std::array::from_fn(|_| Rc::new(Cell::new(None))),
            dragging_seek: None,
            dragging_volume: None,
            dragging_eq_band: None,

            last_mem_refresh: Instant::now(),
        };

        app.recompute_filtered_tracks();
        app.refresh_cover_flow_picks();
        app.recompute_flow_preview();
        app.discovery_feed = lokal_core::discovery::load_cached_feed(&app.db, app.discovery_provider);
        app.db_backups = lokal_core::backup::list_backups(&app.db.paths);
        app.sync_remote_library();
        app.sync_remote_devices();

        if app.telemetry.existing_db_attached && !app.library.tracks.is_empty() {
            app.toast(format!(
                "Loaded {} tracks from existing Lokal library in {:.0} ms",
                app.library.tracks.len(),
                app.telemetry.db_load_ms
            ));
        }

        // Adaptive background ticker (33ms while playing, 80ms while busy, 200ms idle)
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
                            || app.batch_lyrics_progress.is_some()
                            || app.radio_loading
                            || app.lyrics_loading
                            || app.downloads.iter().any(|d| d.status == DownloadStatus::Downloading)
                            || app.sleep_timer_end.is_some()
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

    pub fn palette(&self) -> ThemePalette {
        let accent = AccentOverride::from_key(self.settings.accent_override.as_deref());
        self.theme.palette_with_accent(accent)
    }

    pub fn effective_lyrics_position(&self) -> f64 {
        (self.snapshot.position_secs + (self.settings.lyrics_offset_ms as f64 / 1000.0)).max(0.0)
    }

    pub fn save_settings(&mut self) {
        self.settings.theme = self.theme.key().to_string();
        self.settings.volume = self.snapshot.volume.clamp(0.0, self.settings.max_volume());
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

    pub fn dismiss_overlays(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.input_target != TextInputTarget::None {
            self.input_target = TextInputTarget::None;
            self.text_selected_all = false;
            changed = true;
        }
        if self.context_menu.is_some() {
            self.context_menu = None;
            changed = true;
        }
        if self.show_devices_popover {
            self.show_devices_popover = false;
            changed = true;
        }
        if self.show_downloads_popover {
            self.show_downloads_popover = false;
            changed = true;
        }
        if self.show_search_history {
            self.show_search_history = false;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    pub fn copy_to_clipboard(&mut self, text: String, msg: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.toast(msg);
        cx.notify();
    }

    pub fn sleep_timer_remaining_secs(&self) -> Option<u64> {
        let end = self.sleep_timer_end?;
        let now = Instant::now();
        if end > now {
            Some((end - now).as_secs())
        } else {
            Some(0)
        }
    }

    pub fn set_sleep_timer(&mut self, minutes: Option<u64>, cx: &mut Context<Self>) {
        match minutes {
            Some(m) if m > 0 => {
                self.sleep_timer_end = Some(Instant::now() + Duration::from_secs(m * 60));
                self.toast(format!("Sleep timer set for {m} min"));
            }
            _ => {
                self.sleep_timer_end = None;
                self.toast("Sleep timer turned off");
            }
        }
        cx.notify();
    }

    pub fn cycle_sleep_timer(&mut self, cx: &mut Context<Self>) {
        let next = match self.sleep_timer_remaining_secs() {
            None => Some(15),
            Some(s) if s <= 15 * 60 => Some(30),
            Some(s) if s <= 30 * 60 => Some(45),
            Some(s) if s <= 45 * 60 => Some(60),
            _ => None,
        };
        self.set_sleep_timer(next, cx);
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let prev_status = self.snapshot.status;
        self.snapshot = self.audio.snapshot();
        self.anim_clock = (self.anim_clock + 0.033) % 3600.0;

        // Smoothly interpolate displayed dominant color toward target (ArtworkBackdrop crossfade)
        if !self.settings.performance_mode
            && (self.displayed_dominant.r != self.current_dominant.r
                || self.displayed_dominant.g != self.current_dominant.g
                || self.displayed_dominant.b != self.current_dominant.b)
        {
            self.displayed_dominant =
                crate::theme::lerp_rgb(self.displayed_dominant, self.current_dominant, 0.14);
        }

        // Smooth wheel/coast animation for 3D Cover Flow
        if let Some(target) = self.cover_flow_target {
            let diff = target - self.cover_flow_pos;
            if diff.abs() < 0.008 {
                self.cover_flow_pos = target;
                self.cover_flow_target = None;
            } else {
                self.cover_flow_pos =
                    lokal_core::cover_flow::flow_wheel_ease(self.cover_flow_pos, target, 33.0);
                cx.notify();
            }
        }

        // Drain completed waveform peak extraction
        if let Some(ref rx) = self.waveform_rx {
            if let Ok((tid, peaks)) = rx.try_recv() {
                self.waveform_rx = None;
                let _ = self.db.save_waveform_peaks(&tid, &peaks);
                if self.current_track().map(|t| t.id.as_str()) == Some(tid.as_str()) {
                    self.active_waveform_peaks = peaks;
                    cx.notify();
                }
            }
        }

        // Sleep timer expiry check
        if let Some(end) = self.sleep_timer_end {
            if Instant::now() >= end {
                self.sleep_timer_end = None;
                self.audio.pause();
                self.snapshot = self.audio.snapshot();
                self.toast("Sleep timer ended — playback paused");
                cx.notify();
            }
        }

        if self.snapshot.track_ended && self.active_station.is_none() {
            self.play_next(false, cx);
        }

        if prev_status != self.snapshot.status {
            self.media_keys
                .update_playback(self.snapshot.status, self.snapshot.position_secs);
        }

        // Auto-scroll synced lyrics when active line changes
        if let Some(ref doc) = self.current_lyrics {
            if doc.synced {
                let active = active_line_index(doc, self.effective_lyrics_position());
                if active != self.last_scrolled_lyric_line {
                    self.last_scrolled_lyric_line = active;
                    if let Some(idx) = active {
                        // In inspector lyrics, child 0 is providers bar, child 1 is header, lines start at index 2
                        self.insp_lyrics_scroll.scroll_to_item(idx + 2);
                        self.fs_lyrics_scroll.scroll_to_item(idx);
                    }
                }
            }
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
                invalidate_artwork_cache();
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

        // Check completed Batch Lyrics Index
        if let Some(ref rx) = self.batch_lyrics_rx {
            if let Ok((checked, fetched)) = rx.try_recv() {
                self.batch_lyrics_rx = None;
                self.batch_lyrics_progress = None;
                self.toast(format!(
                    "Batch lyrics complete: fetched {fetched} new lyrics ({checked} tracks checked)"
                ));
                cx.notify();
            }
        }

        // Check Spotify Canvas lookup
        if let Some(ref rx) = self.canvas_rx
            && let Ok((track_id, url_opt)) = rx.try_recv()
        {
            self.canvas_rx = None;
            if let Some(ref u) = url_opt {
                let payload = serde_json::json!({ "url": u, "source": "spotify_canvas" }).to_string();
                let _ = self.db.save_cached_json("motion", &track_id, &payload);
            }
            if self.current_track().map(|t| t.id == track_id).unwrap_or(false) {
                self.active_canvas_url = url_opt;
                cx.notify();
            }
        }

        // Check official Music Video lookup
        if let Some(ref rx) = self.video_rx
            && let Ok((track_id, mv_opt)) = rx.try_recv()
        {
            self.video_rx = None;
            if let Some(ref mv) = mv_opt {
                let payload = serde_json::json!({ "video_id": mv.video_id, "title": mv.title, "url": mv.url }).to_string();
                let _ = self.db.save_cached_json("motion", &format!("mv:{track_id}"), &payload);
            }
            if self.current_track().map(|t| t.id == track_id).unwrap_or(false) {
                if mv_opt.is_some() {
                    self.toast("Official music video match found");
                }
                self.active_music_video = mv_opt;
                cx.notify();
            }
        }

        // Check Home Discovery feed fetch
        if let Some(ref rx) = self.discovery_rx
            && let Ok((prov, feed)) = rx.try_recv()
        {
            self.discovery_rx = None;
            self.discovery_loading = false;
            lokal_core::discovery::save_cached_feed(&self.db, prov, &feed);
            if self.discovery_provider == prov {
                self.discovery_feed = Some(feed);
            }
            cx.notify();
        }

        // Check Online Artist / Album catalogue lookups
        if let Some(ref rx) = self.catalogue_artist_rx
            && let Ok(res) = rx.try_recv()
        {
            self.catalogue_artist_rx = None;
            self.catalogue_loading = false;
            match res {
                Ok(page) => self.online_artist_page = Some(page),
                Err(e) => self.toast(format!("Online artist lookup: {e}")),
            }
            cx.notify();
        }
        if let Some(ref rx) = self.catalogue_album_rx
            && let Ok(res) = rx.try_recv()
        {
            self.catalogue_album_rx = None;
            self.catalogue_loading = false;
            match res {
                Ok(page) => self.online_album_page = Some(page),
                Err(e) => self.toast(format!("Online album lookup: {e}")),
            }
            cx.notify();
        }

        // Check Batch Canvas & Batch Music Video pre-scanners
        if let Some(ref rx) = self.batch_canvas_rx
            && let Ok((checked, found)) = rx.try_recv()
        {
            self.batch_canvas_rx = None;
            self.batch_canvas_progress = None;
            self.toast(format!("Canvas scan complete: {found} found across {checked} tracks"));
            cx.notify();
        }
        if let Some(ref rx) = self.batch_video_rx
            && let Ok((checked, found)) = rx.try_recv()
        {
            self.batch_video_rx = None;
            self.batch_video_progress = None;
            self.toast(format!("Music video scan complete: {found} found across {checked} tracks"));
            cx.notify();
        }

        // Check Soulseek & Monochrome searches
        if let Some(ref rx) = self.soulseek_rx
            && let Ok(res) = rx.try_recv()
        {
            self.soulseek_rx = None;
            self.ext_online_loading = false;
            match res {
                Ok(items) => {
                    self.toast(format!("Soulseek: {} result(s)", items.len()));
                    self.soulseek_results = items;
                }
                Err(e) => self.toast(format!("Soulseek error: {e}")),
            }
            cx.notify();
        }
        if let Some(ref rx) = self.slskd_test_rx
            && let Ok(res) = rx.try_recv()
        {
            self.slskd_test_rx = None;
            match res {
                Ok(true) => self.toast("Connected to slskd (logged in to Soulseek)!"),
                Ok(false) => self.toast("Reached slskd, but not logged in to Soulseek yet"),
                Err(e) => self.toast(format!("slskd unreachable: {e}")),
            }
            cx.notify();
        }
        if let Some(ref rx) = self.monochrome_rx
            && let Ok(res) = rx.try_recv()
        {
            self.monochrome_rx = None;
            self.ext_online_loading = false;
            match res {
                Ok(items) => {
                    self.toast(format!("Monochrome: {} result(s)", items.len()));
                    self.monochrome_results = items;
                }
                Err(e) => self.toast(format!("Monochrome error: {e}")),
            }
            cx.notify();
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
                        self.last_scrolled_lyric_line = None;
                        self.sync_remote_queue_and_lyrics();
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

        // Drain ALL completed concurrent download jobs from persistent channel!
        let mut any_download_completed = false;
        let mut any_download_updated = false;
        while let Ok((job_id, res)) = self.download_rx.try_recv() {
            any_download_updated = true;
            if let Some(job) = self.downloads.iter_mut().find(|j| j.id == job_id) {
                match res {
                    Ok(path) => {
                        let label = path.to_string_lossy().into_owned();
                        job.status = DownloadStatus::Completed(label);
                        any_download_completed = true;
                    }
                    Err(e) => {
                        job.status = DownloadStatus::Failed(e);
                    }
                }
            }
        }
        if any_download_completed {
            self.toast("Download complete — indexing into your library!");
            self.start_background_scan(cx);
        }
        if any_download_updated {
            cx.notify();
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
                        self.sync_remote_devices();
                    }
                    Err(e) => self.toast(format!("LAN scan failed: {e}")),
                }
                cx.notify();
            }
        }

        // Drain async background UPnP cast actions
        while let Ok(res) = self.cast_action_rx.try_recv() {
            match res {
                CastActionResult::Started { device, title } => {
                    self.audio.pause();
                    self.snapshot = self.audio.snapshot();
                    let name = device.name.clone();
                    self.active_cast_device = Some(device);
                    self.sync_remote_devices();
                    self.toast(format!("Casting \"{title}\" to {name}"));
                }
                CastActionResult::Stopped { device_name } => {
                    self.active_cast_device = None;
                    self.sync_remote_devices();
                    self.toast(format!("Stopped casting on {device_name}"));
                }
                CastActionResult::Error(e) => {
                    self.toast(format!("Cast failed: {e}"));
                }
            }
            cx.notify();
        }

        // Sync state with Lokal Link v2 server & process incoming remote/handoff commands
        self.sync_remote_state();
        let remote_cmds = self
            .remote_server
            .as_ref()
            .map(|s| s.poll_commands())
            .unwrap_or_default();
        for cmd in remote_cmds {
            self.handle_remote_command(cmd, cx);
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
            || self.batch_lyrics_progress.is_some()
            || self.batch_canvas_progress.is_some()
            || self.batch_video_progress.is_some()
            || self.discovery_loading
            || self.catalogue_loading
            || self.ext_online_loading
            || self.online_searching
            || self.cast_scanning
            || self.sleep_timer_end.is_some()
            || self.fullscreen != FullscreenMode::None
        {
            cx.notify();
        }
    }

    fn handle_remote_command(&mut self, cmd: RemoteCommand, cx: &mut Context<Self>) {
        match cmd {
            RemoteCommand::Toggle => self.toggle_play_pause(cx),
            RemoteCommand::Play => self.audio.play(),
            RemoteCommand::Pause => self.audio.pause(),
            RemoteCommand::Next => self.play_next(true, cx),
            RemoteCommand::Previous => self.play_previous(cx),
            RemoteCommand::Seek { secs } => self.audio.seek(secs),
            RemoteCommand::Volume { volume } => {
                self.set_volume_clamped(volume, cx);
                return;
            }
            RemoteCommand::ToggleShuffle => {
                self.toggle_shuffle(cx);
                return;
            }
            RemoteCommand::CycleRepeat => {
                self.queue.cycle_repeat();
                self.save_settings();
            }
            RemoteCommand::ToggleLike => {
                if let Some(tidx) = self.current_track_index {
                    self.toggle_like(tidx, cx);
                    return;
                }
            }
            RemoteCommand::PlayTrack { index } => {
                if index < self.library.tracks.len() {
                    let all: Vec<usize> = (0..self.library.tracks.len()).collect();
                    self.play_list(all, index, cx);
                }
            }
            RemoteCommand::PlayTrackId { track_id } => {
                if let Some(&idx) = self.library.id_to_index.get(&track_id) {
                    let all: Vec<usize> = (0..self.library.tracks.len()).collect();
                    self.play_list(all, idx, cx);
                }
            }
            RemoteCommand::QueueNext { track_id } => {
                if let Some(&idx) = self.library.id_to_index.get(&track_id) {
                    self.queue_play_next(idx, cx);
                    return;
                }
            }
            RemoteCommand::QueueAppend { track_id } => {
                if let Some(&idx) = self.library.id_to_index.get(&track_id) {
                    self.queue_append(idx, cx);
                    return;
                }
            }
            RemoteCommand::QueueJump { queue_index } => {
                if let Some(ti) = self.queue.jump_to_index(queue_index) {
                    self.start_track_index(ti, cx);
                    return;
                }
            }
            RemoteCommand::QueueRemove { queue_index } => {
                if self.queue.remove_at(queue_index) {
                    self.sync_remote_queue_and_lyrics();
                }
            }
            RemoteCommand::QueueMove { from, to } => {
                if self.queue.move_active(from, to) {
                    self.sync_remote_queue_and_lyrics();
                }
            }
            RemoteCommand::QueueClear => {
                self.queue.clear();
                self.sync_remote_queue_and_lyrics();
            }
            RemoteCommand::SetSpeed { speed } => {
                self.set_playback_speed(speed.clamp(0.5, 2.0), cx);
                return;
            }
            RemoteCommand::SetEqEnabled { enabled } => {
                self.eq_enabled = enabled;
                self.audio.set_eq(self.eq_enabled, self.eq_gains);
                self.save_settings();
            }
            RemoteCommand::SelectOutput { name } => {
                self.select_output_device(Some(name), cx);
                return;
            }
            RemoteCommand::CastUpnp { device_id } => {
                if let Some(dev) = self
                    .cast_devices
                    .iter()
                    .find(|d| d.id == device_id)
                    .cloned()
                {
                    self.cast_current_to_device(dev, cx);
                    return;
                }
            }
            RemoteCommand::HandoffPull => {
                self.audio.pause();
                self.snapshot = self.audio.snapshot();
                self.toast("Playback handed off to remote device");
            }
            RemoteCommand::HandoffPush {
                track_id,
                title,
                artist,
                position_ms,
                play,
            } => {
                let target_idx = track_id
                    .as_deref()
                    .and_then(|id| self.library.id_to_index.get(id).copied())
                    .or_else(|| {
                        let t_l = title.as_deref()?.to_ascii_lowercase();
                        let a_l = artist.as_deref().unwrap_or("").to_ascii_lowercase();
                        self.library.tracks.iter().position(|t| {
                            t.title.to_ascii_lowercase() == t_l
                                && (a_l.is_empty() || t.artist.to_ascii_lowercase() == a_l)
                        })
                    })
                    .or(self.current_track_index);

                let secs = position_ms as f64 / 1000.0;
                if let Some(idx) = target_idx {
                    if self.current_track_index != Some(idx) {
                        let all: Vec<usize> = (0..self.library.tracks.len()).collect();
                        self.play_list(all, idx, cx);
                    }
                    self.audio.seek(secs);
                    if play {
                        self.audio.play();
                    } else {
                        self.audio.pause();
                    }
                    self.snapshot = self.audio.snapshot();
                    self.toast("Resumed playback from remote Handoff");
                }
            }
        }
        cx.notify();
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
            self.settings.discord_hide_when_paused,
        );
    }

    pub fn sync_remote_config(&self) {
        if let Some(ref srv) = self.remote_server {
            srv.update_config(RemoteConfig {
                device_id: self.remote_device_id.clone(),
                device_name: self.settings.remote_device_name.clone(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                require_pin: self.settings.remote_require_pin,
                pin: self.settings.remote_pin.clone(),
            });
        }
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
                artwork_path: t.artwork_path.clone(),
                liked: t.liked,
            })
            .collect();
        srv.update_library(list);

        let base = srv.base_url();
        let albums: Vec<RemoteAlbumSummary> = self
            .library
            .albums
            .iter()
            .map(|a| {
                let first_id = a
                    .track_indices
                    .first()
                    .and_then(|&ti| self.library.tracks.get(ti))
                    .map(|t| t.id.clone());
                let art_url = first_id.as_ref().map(|id| format!("{base}/api/artwork/{id}"));
                RemoteAlbumSummary {
                    name: a.name.clone(),
                    artist: a.artist.clone(),
                    year: a.year,
                    track_count: a.track_indices.len(),
                    first_track_id: first_id,
                    artwork_url: art_url,
                }
            })
            .collect();
        let artists: Vec<RemoteArtistSummary> = self
            .library
            .artists
            .iter()
            .map(|a| {
                let first_id = a
                    .track_indices
                    .first()
                    .and_then(|&ti| self.library.tracks.get(ti))
                    .map(|t| t.id.clone());
                RemoteArtistSummary {
                    name: a.name.clone(),
                    album_count: a.album_count,
                    track_count: a.track_indices.len(),
                    first_track_id: first_id,
                }
            })
            .collect();
        let playlists: Vec<RemotePlaylistSummary> = self
            .playlists
            .iter()
            .map(|pl| RemotePlaylistSummary {
                id: pl.id.clone(),
                name: pl.name.clone(),
                track_count: pl.track_ids.len(),
                track_ids: pl.track_ids.clone(),
            })
            .collect();
        srv.update_collections(albums, artists, playlists);
        self.sync_remote_queue_and_lyrics();
    }

    pub fn sync_remote_queue_and_lyrics(&self) {
        let Some(ref srv) = self.remote_server else {
            return;
        };
        let cur = self.queue.cursor();
        let items: Vec<RemoteQueueItem> = self
            .queue
            .active_items()
            .iter()
            .enumerate()
            .take(250)
            .filter_map(|(qi, &ti)| {
                let t = self.library.tracks.get(ti)?;
                Some(RemoteQueueItem {
                    queue_index: qi,
                    track_id: t.id.clone(),
                    title: t.title.clone(),
                    artist: t.artist.clone(),
                    album: t.album.clone(),
                    duration_secs: t.duration_secs,
                    quality: t.quality_tier.label().to_string(),
                    is_current: cur == Some(qi),
                })
            })
            .collect();
        srv.update_queue(RemoteQueueSnapshot {
            current_index: cur,
            items,
        });

        let lyrics_snap = if let Some(ref doc) = self.current_lyrics {
            RemoteLyricsSnapshot {
                track_id: self.current_track().map(|t| t.id.clone()),
                synced: doc.synced,
                lines: doc
                    .lines
                    .iter()
                    .map(|l| RemoteLyricLine {
                        time_ms: l.time_secs.map(|s| (s.max(0.0) * 1000.0) as u64),
                        text: l.text.clone(),
                    })
                    .collect(),
            }
        } else {
            RemoteLyricsSnapshot {
                track_id: self.current_track().map(|t| t.id.clone()),
                synced: false,
                lines: Vec::new(),
            }
        };
        srv.update_lyrics(lyrics_snap);
    }

    pub fn sync_remote_devices(&self) {
        let Some(ref srv) = self.remote_server else {
            return;
        };
        let selected_dev = self.audio.selected_device().map(|s| s.to_string());
        let outputs: Vec<RemoteOutputInfo> = self
            .output_devices
            .iter()
            .map(|d| RemoteOutputInfo {
                name: d.name.clone(),
                is_default: d.is_default,
                is_active: match &selected_dev {
                    Some(sel) => sel == &d.name,
                    None => d.is_default,
                },
            })
            .collect();
        let upnp: Vec<RemoteUpnpInfo> = self
            .cast_devices
            .iter()
            .map(|c| RemoteUpnpInfo {
                id: c.id.clone(),
                name: c.name.clone(),
                is_active: self
                    .active_cast_device
                    .as_ref()
                    .map(|a| a.id == c.id)
                    .unwrap_or(false),
            })
            .collect();
        srv.update_devices_state(outputs, upnp);
    }

    pub fn sync_remote_state(&self) {
        let Some(ref srv) = self.remote_server else {
            return;
        };
        let (title, artist, album, quality, artwork_path, track_id, liked) =
            if let Some(ref st) = self.active_station {
                (
                    st.name.clone(),
                    st.country.clone(),
                    "Live Radio".into(),
                    "LIVE".into(),
                    None,
                    Some(st.id.clone()),
                    false,
                )
            } else if let Some(t) = self.current_track() {
                (
                    t.title.clone(),
                    t.artist.clone(),
                    t.album.clone(),
                    t.quality_tier.label().to_string(),
                    t.artwork_path.clone(),
                    Some(t.id.clone()),
                    t.liked,
                )
            } else {
                (
                    "Ready to Play".into(),
                    "Lokal Desktop".into(),
                    String::new(),
                    "LOKAL".into(),
                    None,
                    None,
                    false,
                )
            };

        let active_lyric = self.current_lyrics.as_ref().and_then(|doc| {
            let idx = active_line_index(doc, self.effective_lyrics_position())?;
            doc.lines.get(idx).map(|l| l.text.clone())
        });

        srv.update_state(RemoteStateSnapshot {
            playing: self.snapshot.status == PlaybackStatus::Playing,
            is_live: self.active_station.is_some(),
            title,
            artist,
            album,
            quality,
            position_secs: self.snapshot.position_secs,
            duration_secs: self.effective_duration(),
            server_time_ms: 0,
            volume: self.snapshot.volume,
            playback_speed: self.settings.playback_speed,
            shuffle: self.queue.shuffle,
            repeat: self.settings.repeat.clone(),
            liked,
            eq_enabled: self.eq_enabled,
            output_device: self.snapshot.pipeline.device_name.clone(),
            artwork_rev: 0,
            artwork_path,
            track_id,
            stream_url: None,
            artwork_url: None,
            active_lyric,
            queue_len: self.queue.queue_len(),
            device_name: self.settings.remote_device_name.clone(),
            connected_count: 0,
        });
    }

    pub fn toggle_remote_server(&mut self, cx: &mut Context<Self>) {
        if let Some(mut srv) = self.remote_server.take() {
            srv.stop();
            self.settings.remote_server_enabled = false;
            self.save_settings();
            self.toast("Lokal Link v2 Remote Server stopped");
        } else {
            let cfg = RemoteConfig {
                device_id: self.remote_device_id.clone(),
                device_name: self.settings.remote_device_name.clone(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                require_pin: self.settings.remote_require_pin,
                pin: self.settings.remote_pin.clone(),
            };
            match RemoteServer::start_with_config(self.settings.remote_port, cfg) {
                Ok(srv) => {
                    let url = srv.base_url();
                    self.remote_server = Some(srv);
                    self.settings.remote_server_enabled = true;
                    self.save_settings();
                    self.sync_remote_library();
                    self.sync_remote_devices();
                    self.sync_remote_state();
                    self.toast(format!("Lokal Link v2 live at {url}"));
                }
                Err(e) => self.toast(format!("Could not start Lokal Link server: {e}")),
            }
        }
        cx.notify();
    }

    pub fn regenerate_remote_pin(&mut self, cx: &mut Context<Self>) {
        self.settings.remote_pin = generate_pairing_pin();
        self.save_settings();
        self.sync_remote_config();
        self.toast(format!("New pairing PIN: {}", self.settings.remote_pin));
        cx.notify();
    }

    pub fn set_remote_port(&mut self, port: u16, cx: &mut Context<Self>) {
        self.settings.remote_port = port;
        self.save_settings();
        if self.remote_server.is_some() {
            if let Some(mut old) = self.remote_server.take() {
                old.stop();
            }
            let cfg = RemoteConfig {
                device_id: self.remote_device_id.clone(),
                device_name: self.settings.remote_device_name.clone(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                require_pin: self.settings.remote_require_pin,
                pin: self.settings.remote_pin.clone(),
            };
            match RemoteServer::start_with_config(port, cfg) {
                Ok(srv) => {
                    let url = srv.base_url();
                    self.remote_server = Some(srv);
                    self.sync_remote_library();
                    self.sync_remote_devices();
                    self.sync_remote_state();
                    self.toast(format!("Lokal Link moved to {url}"));
                }
                Err(e) => self.toast(format!("Port {port} failed: {e}")),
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

    /// Runs UPnP SOAP casting on a background thread so the UI never freezes.
    pub fn cast_current_to_device(&mut self, device: CastDevice, cx: &mut Context<Self>) {
        let Some(track) = self.current_track().cloned() else {
            self.toast("Play or select a local track before casting");
            cx.notify();
            return;
        };
        if self.remote_server.is_none() {
            let cfg = RemoteConfig {
                device_id: self.remote_device_id.clone(),
                device_name: self.settings.remote_device_name.clone(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                require_pin: false, // UPnP TVs/speakers don't send custom PIN headers
                pin: self.settings.remote_pin.clone(),
            };
            match RemoteServer::start_with_config(self.settings.remote_port, cfg) {
                Ok(srv) => {
                    self.remote_server = Some(srv);
                    self.sync_remote_library();
                    self.sync_remote_devices();
                }
                Err(e) => {
                    self.toast(format!("Need LAN media server for casting: {e}"));
                    cx.notify();
                    return;
                }
            }
        }
        let base = self.remote_server.as_ref().unwrap().base_url();
        let pin_suffix = if self.settings.remote_require_pin {
            format!("?pin={}", self.settings.remote_pin)
        } else {
            String::new()
        };
        let media_url = format!("{base}/api/stream/{}{pin_suffix}", track.id);
        let tx = self.cast_action_tx.clone();
        self.toast(format!("Connecting to {}…", device.name));
        std::thread::spawn(move || {
            match cast_url_to_renderer(&device, &media_url, &track.title, &track.artist) {
                Ok(()) => {
                    let _ = tx.send(CastActionResult::Started {
                        device,
                        title: track.title,
                    });
                }
                Err(e) => {
                    let _ = tx.send(CastActionResult::Error(e.to_string()));
                }
            }
        });
        cx.notify();
    }

    /// Stops UPnP renderer on a background thread so the UI never blocks.
    pub fn stop_casting(&mut self, device: CastDevice, cx: &mut Context<Self>) {
        let tx = self.cast_action_tx.clone();
        let name = device.name.clone();
        self.active_cast_device = None;
        self.sync_remote_devices();
        std::thread::spawn(move || {
            let _ = stop_renderer(&device);
            let _ = tx.send(CastActionResult::Stopped { device_name: name });
        });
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
        if let Some(ref custom) = self.settings.download_folder {
            let pb = PathBuf::from(custom);
            if !custom.trim().is_empty() {
                let _ = std::fs::create_dir_all(&pb);
                if !self.music_folders.contains(&pb) {
                    self.music_folders.push(pb.clone());
                    let _ = self.db.save_music_folders(&self.music_folders);
                }
                return pb;
            }
        }
        if let Some(first) = self.music_folders.first() {
            return first.clone();
        }
        let dir = self.db.paths.data_dir.join("downloads");
        let _ = std::fs::create_dir_all(&dir);
        self.music_folders.push(dir.clone());
        let _ = self.db.save_music_folders(&self.music_folders);
        dir
    }

    pub fn pick_download_folder(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(folder) = rfd::AsyncFileDialog::new()
                .set_title("Select Download Folder for Lokal")
                .pick_folder()
                .await
            {
                let folder = folder.path().to_path_buf();
                let _ = this.update(cx, |this, cx| {
                    this.settings.download_folder = Some(folder.to_string_lossy().into_owned());
                    this.save_settings();
                    this.toast(format!("Download folder set to {}", folder.display()));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn reset_download_folder(&mut self, cx: &mut Context<Self>) {
        self.settings.download_folder = None;
        self.save_settings();
        self.toast("Download folder reset to first music folder");
        cx.notify();
    }

    pub fn download_online_result(&mut self, track: OnlineTrack, cx: &mut Context<Self>) {
        let dest = self.download_destination_dir();
        let fmt = self.settings.download_format;
        let job_id = format!("dl-{}", uuid::Uuid::new_v4());
        self.downloads.insert(
            0,
            DownloadJob {
                id: job_id.clone(),
                title: format!("{} — {}", track.title, track.artist),
                source_label: track.source_label.clone(),
                status: DownloadStatus::Downloading,
            },
        );
        self.download_retries
            .insert(job_id.clone(), DownloadRetryKind::Online(track.clone()));
        let toast_title = track.title.clone();
        let tx = self.download_tx.clone();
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
        let job_id = format!("url-{}", uuid::Uuid::new_v4());
        self.downloads.insert(
            0,
            DownloadJob {
                id: job_id.clone(),
                title: url.clone(),
                source_label: format!("yt-dlp ({})", fmt.label()),
                status: DownloadStatus::Downloading,
            },
        );
        self.download_retries
            .insert(job_id.clone(), DownloadRetryKind::Url(url.clone()));
        let tx = self.download_tx.clone();
        std::thread::spawn(move || {
            let res = download_url_ytdlp(&url, &dest, fmt).map_err(|e| e.to_string());
            let _ = tx.send((job_id, res));
        });
        self.toast("Downloading URL via yt-dlp…");
        cx.notify();
    }

    pub fn retry_download(&mut self, job_id: &str, cx: &mut Context<Self>) {
        let Some(kind) = self.download_retries.get(job_id).cloned() else {
            return;
        };
        if let Some(job) = self.downloads.iter_mut().find(|j| j.id == job_id) {
            job.status = DownloadStatus::Downloading;
        }
        let dest = self.download_destination_dir();
        let fmt = self.settings.download_format;
        let tx = self.download_tx.clone();
        let jid = job_id.to_string();
        std::thread::spawn(move || {
            let res = match kind {
                DownloadRetryKind::Online(track) => {
                    download_online_track(&track, &dest, fmt).map_err(|e| e.to_string())
                }
                DownloadRetryKind::Url(url) => {
                    download_url_ytdlp(&url, &dest, fmt).map_err(|e| e.to_string())
                }
            };
            let _ = tx.send((jid, res));
        });
        self.toast("Retrying download…");
        cx.notify();
    }

    pub fn remove_download(&mut self, job_id: &str, cx: &mut Context<Self>) {
        self.downloads.retain(|j| j.id != job_id);
        self.download_retries.remove(job_id);
        cx.notify();
    }

    pub fn clear_completed_downloads(&mut self, cx: &mut Context<Self>) {
        self.downloads
            .retain(|j| matches!(j.status, DownloadStatus::Downloading));
        let active_ids: std::collections::HashSet<String> =
            self.downloads.iter().map(|j| j.id.clone()).collect();
        self.download_retries
            .retain(|k, _| active_ids.contains(k));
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

        let mut list = self.library.filter_and_sort(
            &self.search_query,
            self.quality_filter,
            self.sort_order,
            subset.as_deref(),
        );

        let min_len = self.settings.min_track_duration_secs as f64;
        if min_len > 0.0 && matches!(self.page, NavPage::Library) {
            list.retain(|&idx| {
                self.library
                    .tracks
                    .get(idx)
                    .map(|t| t.duration_secs >= min_len || t.duration_secs <= 0.0)
                    .unwrap_or(true)
            });
        }
        self.filtered_tracks = list;
    }

    pub fn navigate(&mut self, page: NavPage, cx: &mut Context<Self>) {
        if self.page != page {
            self.nav_back.push(self.page.clone());
            if self.nav_back.len() > 50 {
                self.nav_back.remove(0);
            }
            self.nav_forward.clear();
        }
        if page == NavPage::Recap {
            self.recap_report = build_recap(&self.play_history, &self.library, self.recap_period);
        }
        if page == NavPage::Radio && self.radio_stations.is_empty() && !self.radio_loading {
            self.load_radio_stations(cx);
        }
        self.confirm_delete_playlist_id = None;
        self.context_menu = None;
        self.show_devices_popover = false;
        self.show_downloads_popover = false;
        self.show_search_history = false;
        self.selected_track_indices.clear();
        self.last_selected_row = None;
        self.show_selection_playlist_picker = false;
        self.online_artist_page = None;
        self.online_album_page = None;
        self.artist_release_filter = ArtistReleaseFilter::All;
        if matches!(page, NavPage::Settings) {
            self.db_backups = lokal_core::backup::list_backups(&self.db.paths);
        }
        self.page = page;
        self.fullscreen = FullscreenMode::None;
        self.recompute_filtered_tracks();
        cx.notify();
    }

    pub fn navigate_back(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.nav_back.pop() {
            self.nav_forward.push(self.page.clone());
            self.page = prev;
            self.fullscreen = FullscreenMode::None;
            self.recompute_filtered_tracks();
            cx.notify();
        }
    }

    pub fn navigate_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.nav_forward.pop() {
            self.nav_back.push(self.page.clone());
            self.page = next;
            self.fullscreen = FullscreenMode::None;
            self.recompute_filtered_tracks();
            cx.notify();
        }
    }

    pub fn push_search_history(&mut self, query: &str) {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return;
        }
        self.settings
            .search_history
            .retain(|q| !q.eq_ignore_ascii_case(trimmed));
        self.settings.search_history.insert(0, trimmed.to_string());
        self.settings.search_history.truncate(12);
        self.save_settings();
    }

    pub fn refresh_cover_flow_picks(&mut self) {
        let total = self.library.tracks.len();
        if total == 0 {
            self.cover_flow_picks.clear();
            self.cover_flow_pos = 0.0;
            self.cover_flow_target = None;
            return;
        }
        // Prefer unique albums with artwork first, shuffled deterministically by timestamp.
        let mut seen_albums = std::collections::HashSet::new();
        let mut candidates: Vec<usize> = Vec::new();
        for (i, t) in self.library.tracks.iter().enumerate() {
            if t.artwork_path.is_some() && seen_albums.insert(t.album.to_ascii_lowercase()) {
                candidates.push(i);
            }
        }
        if candidates.len() < 12 {
            for i in 0..total {
                if !candidates.contains(&i) {
                    candidates.push(i);
                }
                if candidates.len() >= 24 {
                    break;
                }
            }
        }
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x517c_c1b7_2722_0a95);
        for i in (1..candidates.len()).rev() {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let j = ((seed >> 33) as usize) % (i + 1);
            candidates.swap(i, j);
        }
        candidates.truncate(21);
        let mid = (candidates.len() / 2) as f32;
        self.cover_flow_picks = candidates;
        self.cover_flow_pos = mid;
        self.cover_flow_target = None;
        self.cover_flow_flipped = false;
    }

    pub fn flow_mood(&self) -> lokal_core::flow::FlowMood {
        match self.settings.flow_mood.as_str() {
            "love" => lokal_core::flow::FlowMood::Love,
            "workout" => lokal_core::flow::FlowMood::Workout,
            "chill" => lokal_core::flow::FlowMood::Chill,
            "party" => lokal_core::flow::FlowMood::Party,
            "focus" => lokal_core::flow::FlowMood::Focus,
            "melancholy" => lokal_core::flow::FlowMood::Melancholy,
            _ => lokal_core::flow::FlowMood::Flow,
        }
    }

    pub fn set_flow_mood(&mut self, mood: lokal_core::flow::FlowMood, cx: &mut Context<Self>) {
        self.settings.flow_mood = mood.label().to_ascii_lowercase();
        self.recompute_flow_preview();
        self.save_settings();
        cx.notify();
    }

    pub fn cycle_flow_genre(&mut self, genre: &str, cx: &mut Context<Self>) {
        let key = genre.trim().to_ascii_lowercase();
        let next = match self.settings.flow_tuner.genres.get(&key).copied() {
            None => Some(true),        // boost
            Some(true) => Some(false), // exclude
            Some(false) => None,       // neutral
        };
        match next {
            Some(v) => {
                self.settings.flow_tuner.genres.insert(key, v);
            }
            None => {
                self.settings.flow_tuner.genres.remove(&key);
            }
        }
        self.recompute_flow_preview();
        self.save_settings();
        cx.notify();
    }

    pub fn recompute_flow_preview(&mut self) {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(42);
        self.flow_preview_indices = lokal_core::flow::pick_flow_indices(
            &self.library.tracks,
            self.flow_mood(),
            &self.settings.flow_tuner,
            30,
            &std::collections::HashSet::new(),
            seed,
        );
    }

    pub fn start_flow_session(&mut self, cx: &mut Context<Self>) {
        self.recompute_flow_preview();
        if self.flow_preview_indices.is_empty() {
            self.toast("No matching tracks for this Flow mood");
            cx.notify();
            return;
        }
        self.flow_active = true;
        let list = self.flow_preview_indices.clone();
        self.play_list(list, 0, cx);
        self.toast(format!("Playing {} Flow", self.flow_mood().label()));
    }

    pub fn save_flow_as_playlist(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .flow_preview_indices
            .iter()
            .filter_map(|&i| self.library.tracks.get(i).map(|t| t.id.clone()))
            .collect();
        if ids.is_empty() {
            return;
        }
        let name = format!("{} Flow Mix", self.flow_mood().label());
        if let Ok(pl) = self.db.create_playlist(&name) {
            for tid in &ids {
                let _ = self.db.add_track_to_playlist(&pl.id, tid);
            }
            self.playlists = self.db.load_playlists().unwrap_or_default();
            self.toast(format!("Saved \"{name}\" ({} tracks)", ids.len()));
            cx.notify();
        }
    }

    pub fn set_autoeq_profile(&mut self, profile_id: Option<String>, cx: &mut Context<Self>) {
        self.settings.autoeq_profile_id = profile_id.clone();
        self.audio.set_autoeq_profile(profile_id.clone());
        self.save_settings();
        if let Some(id) = profile_id.as_deref() {
            if let Some(prof) = lokal_core::autoeq::find_profile(id) {
                self.toast(format!("AutoEQ enabled: {}", prof.display_name()));
            }
        } else {
            self.toast("AutoEQ disabled");
        }
        cx.notify();
    }

    pub fn like_burst_progress(&self) -> f32 {
        let Some(at) = self.like_burst_at else {
            return 0.0;
        };
        let p = at.elapsed().as_secs_f32() / 0.55;
        if p >= 1.0 { 0.0 } else { p }
    }

    pub fn navigate_to_artist_name(&mut self, name: &str, cx: &mut Context<Self>) {
        let target = name.trim().to_ascii_lowercase();
        if let Some(idx) = self.library.artists.iter().position(|a| {
            let al = a.name.to_ascii_lowercase();
            al == target || al.contains(&target)
        }) {
            self.navigate(NavPage::ArtistDetail(idx), cx);
        }
    }

    pub fn navigate_to_track_album(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let Some(track) = self.library.tracks.get(track_idx) else {
            return;
        };
        let target_album = track.album.to_ascii_lowercase();
        if let Some(alb_idx) = self
            .library
            .albums
            .iter()
            .position(|a| a.name.to_ascii_lowercase() == target_album)
        {
            self.navigate(NavPage::AlbumDetail(alb_idx), cx);
        }
    }

    pub fn navigate_to_track_artist(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let Some(track) = self.library.tracks.get(track_idx) else {
            return;
        };
        let target_artist = track.artist.to_ascii_lowercase();
        if let Some(art_idx) = self
            .library
            .artists
            .iter()
            .position(|a| a.name.to_ascii_lowercase() == target_artist)
        {
            self.navigate(NavPage::ArtistDetail(art_idx), cx);
        }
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
        let recent = self.db.recent_played_track_ids(200);
        let ctx = ShuffleContext {
            tracks: &self.library.tracks,
            persisted_recent_ids: &recent,
        };
        if let Some(track_idx) = self.queue.set_queue_with_context(indices, Some(start_pos), Some(&ctx)) {
            self.start_track_index(track_idx, cx);
        }
    }

    pub fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        let recent = self.db.recent_played_track_ids(200);
        let ctx = ShuffleContext {
            tracks: &self.library.tracks,
            persisted_recent_ids: &recent,
        };
        self.queue.toggle_shuffle_with_context(Some(&ctx));
        self.save_settings();
        self.sync_remote_queue_and_lyrics();
        cx.notify();
    }

    pub fn queue_play_next(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let title = self
            .library
            .tracks
            .get(track_idx)
            .map(|t| t.title.clone())
            .unwrap_or_default();
        self.queue.push_next(track_idx);
        self.sync_remote_queue_and_lyrics();
        self.toast(format!("Queued next: {title}"));
        cx.notify();
    }

    pub fn queue_append(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let title = self
            .library
            .tracks
            .get(track_idx)
            .map(|t| t.title.clone())
            .unwrap_or_default();
        self.queue.push_back(track_idx);
        self.sync_remote_queue_and_lyrics();
        self.toast(format!("Added to queue: {title}"));
        cx.notify();
    }

    pub fn queue_move_upcoming(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if self.queue.move_upcoming(from, to) {
            self.sync_remote_queue_and_lyrics();
            cx.notify();
        }
    }

    pub fn save_queue_as_playlist(&mut self, cx: &mut Context<Self>) {
        let items = self.queue.active_items().to_vec();
        if items.is_empty() {
            self.toast("Queue is empty");
            cx.notify();
            return;
        }
        let stamp = chrono::Local::now().format("%b %d %H:%M");
        let name = format!("Queue {stamp}");
        if let Ok(mut pl) = self.db.create_playlist(&name) {
            for &ti in &items {
                if let Some(t) = self.library.tracks.get(ti) {
                    let _ = self.db.add_track_to_playlist(&pl.id, &t.id);
                    pl.track_ids.push(t.id.clone());
                }
            }
            let count = pl.track_ids.len();
            self.playlists.insert(0, pl);
            self.sync_remote_library();
            self.toast(format!("Saved queue as \"{name}\" ({count} tracks)"));
        }
        cx.notify();
    }

    pub fn open_context_menu(
        &mut self,
        track_idx: usize,
        row_pos: Option<usize>,
        pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let x: f32 = pos.x.into();
        let y: f32 = pos.y.into();
        self.show_devices_popover = false;
        self.context_menu = Some(TrackContextMenu {
            track_idx,
            row_pos,
            x: x.max(12.0),
            y: y.max(54.0),
            confirm_delete: false,
        });
        cx.notify();
    }

    pub fn reveal_track_folder(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let Some(track) = self.library.tracks.get(track_idx) else {
            return;
        };
        let parent = Path::new(&track.file_path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.db.paths.data_dir.clone());
        open_folder_in_os(parent);
        self.toast("Opened folder in file manager");
        cx.notify();
    }

    pub fn open_db_folder(&mut self, cx: &mut Context<Self>) {
        open_folder_in_os(self.db.paths.data_dir.clone());
        self.toast("Opened Lokal database folder");
        cx.notify();
    }

    pub fn delete_track_from_library(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let Some(track) = self.library.tracks.get(track_idx).cloned() else {
            return;
        };
        if self.current_track_index == Some(track_idx) {
            self.audio.stop();
            self.current_track_index = None;
            self.current_lyrics = None;
        }
        if self.db.delete_track(&track.id).is_ok() {
            self.reload_library_from_db();
            self.toast(format!("Removed \"{}\" from library", track.title));
        }
        self.context_menu = None;
        cx.notify();
    }

    pub fn shuffle_all(&mut self, cx: &mut Context<Self>) {
        if self.library.tracks.is_empty() {
            self.toast("Add a music folder or play the 24-bit Demo Track first");
            cx.notify();
            return;
        }
        let indices: Vec<usize> = (0..self.library.tracks.len()).collect();
        let recent = self.db.recent_played_track_ids(200);
        let ctx = ShuffleContext {
            tracks: &self.library.tracks,
            persisted_recent_ids: &recent,
        };
        let first = self.queue.set_queue_shuffled(indices, Some(&ctx));
        self.save_settings();
        if let Some(track_idx) = first {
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
        self.editing_tags_track_idx = None;
        self.show_add_to_playlist = false;
        self.scrobbled_current_track = false;
        self.last_scrolled_lyric_line = None;
        self.current_track_index = Some(track_idx);
        self.current_dominant = track
            .artwork_path
            .as_deref()
            .map(|p| self.artwork.dominant_color(p))
            .unwrap_or(RgbColor::DEFAULT_ACCENT);

        // Apply ReplayGain properly when enabled
        if self.settings.replaygain_enabled {
            let rg_db = read_replaygain_db(Path::new(&track.file_path));
            self.audio.set_replaygain_db(rg_db);
        } else {
            self.audio.set_replaygain_db(None);
        }

        // Load cached waveform peaks or extract in background for Waveform seekbar
        if let Some(peaks) = self.db.get_waveform_peaks(&track.id) {
            self.active_waveform_peaks = peaks;
            self.waveform_rx = None;
        } else {
            self.active_waveform_peaks.clear();
            let fp = PathBuf::from(&track.file_path);
            if fp.exists() {
                let tid = track.id.clone();
                let (tx, rx) = mpsc::channel();
                self.waveform_rx = Some(rx);
                std::thread::spawn(move || {
                    if let Ok(peaks) = lokal_core::waveform::extract_waveform_peaks(
                        &fp,
                        lokal_core::waveform::DEFAULT_WAVEFORM_BARS,
                    ) {
                        let _ = tx.send((tid, peaks));
                    }
                });
            }
        }

        // Load local/embedded/cached lyrics immediately
        let cached = self.db.get_cached_lyrics(&track.id).ok().flatten();
        self.current_lyrics = load_local_lyrics(&track, cached);
        self.lyrics_loading = false;
        self.lyrics_rx = None;

        if self.current_lyrics.is_none() && self.settings.auto_fetch_lyrics {
            self.request_online_lyrics(self.lyrics_provider, cx);
        }

        // Load cached Spotify Canvas / Motion Cover (never refetches on every switch)
        self.active_canvas_url = None;
        self.canvas_rx = None;
        let canvas_disabled = self.settings.disabled_canvas_tracks.contains(&track.id);
        if !canvas_disabled {
            if let Some((raw, _)) = self.db.get_cached_json("motion", &track.id)
                && let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
            {
                self.active_canvas_url = v.get("url").and_then(|s| s.as_str()).map(|s| s.to_string());
            } else if !self.settings.spotify_sp_dc.trim().is_empty() {
                let tid = track.id.clone();
                let title = track.title.clone();
                let artist = track.artist.clone();
                let album = track.album.clone();
                let sp_dc = self.settings.spotify_sp_dc.trim().to_string();
                let (tx, rx) = mpsc::channel();
                self.canvas_rx = Some(rx);
                std::thread::spawn(move || {
                    let url = lokal_core::motion_art::fetch_spotify_canvas_for_cookie(&title, &artist, &album, &sp_dc)
                        .map(|mc| mc.url);
                    let _ = tx.send((tid, url));
                });
            }
        }

        // Load cached Music Video match if already scanned
        self.active_music_video = None;
        self.video_rx = None;
        if let Some((raw, _)) = self.db.get_cached_json("motion", &format!("mv:{}", track.id))
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
            && let (Some(vid), Some(url)) = (
                v.get("video_id").and_then(|s| s.as_str()),
                v.get("url").and_then(|s| s.as_str()),
            )
        {
            self.active_music_video = Some(lokal_core::music_video::MusicVideoMatch {
                video_id: vid.to_string(),
                title: v.get("title").and_then(|s| s.as_str()).unwrap_or(&track.title).to_string(),
                channel: String::new(),
                duration_secs: track.duration_secs,
                url: url.to_string(),
                score: 0,
            });
        }

        // Respect auto_show_fullscreen_lyrics setting when Fullscreen Player is already open
        if self.fullscreen == FullscreenMode::Player && self.settings.auto_show_fullscreen_lyrics {
            self.fullscreen = FullscreenMode::Lyrics;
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
        self.sync_remote_queue_and_lyrics();
        self.sync_remote_state();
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
        let recent = self.db.recent_played_track_ids(200);
        let ctx = ShuffleContext {
            tracks: &self.library.tracks,
            persisted_recent_ids: &recent,
        };
        if let Some(next_idx) = self.queue.next_with_context(manual, Some(&ctx)) {
            self.start_track_index(next_idx, cx);
            return;
        }
        // Autoplay Similar Tracks when queue finishes naturally
        if !manual && self.settings.autoplay_similar && self.library.tracks.len() > 1 {
            if let Some(sim) = self.pick_similar_track() {
                self.queue.push_back(sim);
                if let Some(next_idx) = self.queue.next(false) {
                    self.start_track_index(next_idx, cx);
                }
            }
        }
    }

    fn pick_similar_track(&self) -> Option<usize> {
        let cur = self.current_track_index?;
        let cur_track = self.library.tracks.get(cur)?;
        let cur_genre = cur_track.genre.as_deref().unwrap_or("").to_ascii_lowercase();
        let cur_artist = cur_track.artist.to_ascii_lowercase();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as usize)
            .unwrap_or(7);

        let same_genre_or_artist: Vec<usize> = self
            .library
            .tracks
            .iter()
            .enumerate()
            .filter(|&(i, t)| {
                i != cur
                    && ((!cur_genre.is_empty()
                        && t.genre
                            .as_deref()
                            .map(|g| g.to_ascii_lowercase().contains(&cur_genre))
                            .unwrap_or(false))
                        || t.artist.to_ascii_lowercase() == cur_artist)
            })
            .map(|(i, _)| i)
            .collect();

        if !same_genre_or_artist.is_empty() {
            return Some(same_genre_or_artist[seed % same_genre_or_artist.len()]);
        }
        let n = self.library.tracks.len();
        let mut pick = seed % n;
        if pick == cur {
            pick = (pick + 1) % n;
        }
        Some(pick)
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

    pub fn set_volume_clamped(&mut self, vol: f32, cx: &mut Context<Self>) {
        let clamped = vol.clamp(0.0, self.settings.max_volume());
        self.audio.set_volume(clamped);
        self.snapshot = self.audio.snapshot();
        self.save_settings();
        cx.notify();
    }

    pub fn adjust_volume_delta(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = (self.snapshot.volume + delta).clamp(0.0, self.settings.max_volume());
        self.set_volume_clamped(next, cx);
    }

    pub fn volume_from_click(&mut self, is_fullscreen: bool, x: Pixels, cx: &mut Context<Self>) {
        let slot = if is_fullscreen {
            &self.fs_vol_bounds
        } else {
            &self.vol_bounds
        };
        if let Some(r) = ratio_from_x(slot, x) {
            let max_v = self.settings.max_volume();
            self.set_volume_clamped(r * max_v, cx);
        }
    }

    pub fn toggle_replaygain(&mut self, cx: &mut Context<Self>) {
        self.settings.replaygain_enabled = !self.settings.replaygain_enabled;
        if self.settings.replaygain_enabled {
            if let Some(track) = self.current_track() {
                let rg_db = read_replaygain_db(Path::new(&track.file_path));
                self.audio.set_replaygain_db(rg_db);
                if let Some(db) = rg_db {
                    self.toast(format!("ReplayGain ON ({db:+.1} dB on current track)"));
                } else {
                    self.toast("ReplayGain ON (no RG tag on current track)");
                }
            } else {
                self.toast("ReplayGain ON");
            }
        } else {
            self.audio.set_replaygain_db(None);
            self.toast("ReplayGain OFF");
        }
        self.save_settings();
        cx.notify();
    }

    pub fn toggle_volume_boost(&mut self, cx: &mut Context<Self>) {
        self.settings.volume_boost_enabled = !self.settings.volume_boost_enabled;
        if !self.settings.volume_boost_enabled && self.snapshot.volume > 1.0 {
            self.audio.set_volume(1.0);
            self.snapshot = self.audio.snapshot();
        }
        self.save_settings();
        self.toast(if self.settings.volume_boost_enabled {
            "Volume Booster ON (up to 150%, soft-limited)"
        } else {
            "Volume Booster OFF (100% ceiling)"
        });
        cx.notify();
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

    pub fn adjust_lyrics_offset(&mut self, delta_ms: i32, cx: &mut Context<Self>) {
        self.settings.lyrics_offset_ms = (self.settings.lyrics_offset_ms + delta_ms).clamp(-5000, 5000);
        self.save_settings();
        cx.notify();
    }

    pub fn reset_lyrics_offset(&mut self, cx: &mut Context<Self>) {
        self.settings.lyrics_offset_ms = 0;
        self.save_settings();
        cx.notify();
    }

    pub fn clear_lyrics_cache(&mut self, cx: &mut Context<Self>) {
        match self.db.clear_lyrics_cache() {
            Ok(n) => self.toast(format!("Cleared {n} cached lyrics entries")),
            Err(e) => self.toast(format!("Failed to clear lyrics cache: {e}")),
        }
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

    pub fn refresh_output_devices(&mut self, cx: &mut Context<Self>) {
        self.output_devices = AudioEngine::list_output_devices();
        self.sync_remote_devices();
        self.toast(format!(
            "Refreshed audio outputs ({} device(s) found)",
            self.output_devices.len()
        ));
        cx.notify();
    }

    pub fn select_output_device(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        match self.audio.set_output_device(name.clone()) {
            Ok(()) => {
                self.settings.output_device = name.clone();
                self.save_settings();
                self.sync_remote_devices();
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
            self.like_burst_at = Some(Instant::now());
        } else {
            self.library.stats.liked_count = self.library.stats.liked_count.saturating_sub(1);
        }
        if matches!(self.page, NavPage::Liked) || self.quality_filter == QualityFilter::Liked {
            self.recompute_filtered_tracks();
        }
        self.sync_remote_library();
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
        cx.spawn(async move |this, cx| {
            if let Some(path) = rfd::AsyncFileDialog::new()
                .set_title("Import .lrc or .ttml Lyrics")
                .add_filter("Lyrics", &["lrc", "ttml", "txt"])
                .pick_file()
                .await
            {
                let path = path.path().to_path_buf();
                if let Ok(raw) = std::fs::read_to_string(path) {
                    if let Some(doc) = parse_lyrics(&raw, "Imported File") {
                        let ltype = if doc.synced { "synced" } else { "plain" };
                        let _ = this.update(cx, |this, cx| {
                            let _ = this
                                .db
                                .save_cached_lyrics(&track.id, ltype, &raw, "Imported File");
                            this.current_lyrics = Some(doc);
                            this.last_scrolled_lyric_line = None;
                            this.sync_remote_queue_and_lyrics();
                            this.toast("Imported lyrics and saved to cache");
                            cx.notify();
                        });
                    } else {
                        let _ = this.update(cx, |this, cx| {
                            this.toast("Could not parse lyrics file");
                            cx.notify();
                        });
                    }
                }
            }
        })
        .detach();
    }

    pub fn begin_edit_tags_for(&mut self, track_idx: usize, cx: &mut Context<Self>) {
        let Some(t) = self.library.tracks.get(track_idx).cloned() else {
            return;
        };
        self.inspector_open = true;
        self.inspector_tab = InspectorTab::Details;
        self.editing_tags = true;
        self.editing_tags_track_idx = Some(track_idx);
        self.tag_title = t.title;
        self.tag_artist = t.artist;
        self.tag_album = t.album;
        self.tag_genre = t.genre.unwrap_or_default();
        self.tag_year = t.year.map(|y| y.to_string()).unwrap_or_default();
        self.input_target = TextInputTarget::TagTitle;
        self.text_selected_all = false;
        cx.notify();
    }

    pub fn save_edited_tags(&mut self, cx: &mut Context<Self>) {
        let target_idx = self.editing_tags_track_idx.or(self.current_track_index);
        let Some(track) = target_idx.and_then(|i| self.library.tracks.get(i)).cloned() else {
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
        let disk_res = write_audio_tags(Path::new(&track.file_path), &edit);
        let _ = self.db.update_track_metadata(&track.id, &edit);
        self.reload_library_from_db();
        self.editing_tags = false;
        self.editing_tags_track_idx = None;
        self.input_target = TextInputTarget::None;
        match disk_res {
            Ok(()) => self.toast("Saved metadata tags to audio file and lokal.db"),
            Err(e) => self.toast(format!("Updated DB (disk tag write skipped: {e})")),
        }
        cx.notify();
    }

    pub fn scan_duplicates(&mut self, cx: &mut Context<Self>) {
        let mut counts: HashMap<String, (String, String, usize)> = HashMap::new();
        for t in &self.library.tracks {
            let key = format!(
                "{}||{}",
                t.title.trim().to_ascii_lowercase(),
                t.artist.trim().to_ascii_lowercase()
            );
            let entry = counts
                .entry(key)
                .or_insert_with(|| (t.title.clone(), t.artist.clone(), 0));
            entry.2 += 1;
        }
        let mut dups: Vec<DuplicateGroup> = counts
            .into_values()
            .filter(|(_, _, c)| *c > 1)
            .map(|(title, artist, count)| DuplicateGroup {
                title,
                artist,
                count,
            })
            .collect();
        dups.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.title.cmp(&b.title)));
        let groups_n = dups.len();
        let extra_files: usize = dups.iter().map(|g| g.count - 1).sum();
        self.duplicate_groups = dups;
        self.duplicate_scan_ran = true;
        if groups_n == 0 {
            self.toast("No duplicate tracks found in your library!");
        } else {
            self.toast(format!(
                "Found {groups_n} duplicate track group(s) ({extra_files} extra copy/copies)"
            ));
        }
        cx.notify();
    }

    pub fn start_batch_lyrics_index(&mut self, cx: &mut Context<Self>) {
        if self.batch_lyrics_progress.is_some() {
            return;
        }
        let missing: Vec<Track> = self
            .library
            .tracks
            .iter()
            .filter(|t| self.db.get_cached_lyrics(&t.id).ok().flatten().is_none())
            .take(100)
            .cloned()
            .collect();
        if missing.is_empty() {
            self.toast("All library tracks already have cached lyrics!");
            cx.notify();
            return;
        }
        let progress = Arc::new(BatchLyricsProgress::default());
        progress.total.store(missing.len(), Ordering::Relaxed);
        let prog_bg = Arc::clone(&progress);
        let paths = self.db.paths.clone();
        let (tx, rx) = mpsc::channel();
        self.batch_lyrics_progress = Some(progress);
        self.batch_lyrics_rx = Some(rx);

        std::thread::spawn(move || {
            let db_bg = LokalDb::open(paths).ok();
            let mut fetched = 0usize;
            let mut checked = 0usize;
            for track in missing {
                if let Some((doc, raw)) = fetch_online_lyrics(&track, LyricsProvider::Auto) {
                    if let Some(ref db) = db_bg {
                        let ltype = if doc.synced { "synced" } else { "plain" };
                        let _ = db.save_cached_lyrics(&track.id, ltype, &raw, &doc.source);
                    }
                    fetched += 1;
                    prog_bg.fetched.fetch_add(1, Ordering::Relaxed);
                }
                checked += 1;
                prog_bg.checked.fetch_add(1, Ordering::Relaxed);
            }
            prog_bg.done.store(true, Ordering::Release);
            let _ = tx.send((checked, fetched));
        });
        self.toast("Batch indexing missing lyrics in background…");
        cx.notify();
    }

    pub fn export_history_json(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(dest) = rfd::AsyncFileDialog::new()
                .set_title("Export Listening History JSON")
                .set_file_name("lokal-listening-history.json")
                .add_filter("JSON", &["json"])
                .save_file()
                .await
            {
                let dest = dest.path().to_path_buf();
                let _ = this.update(cx, |this, cx| {
                    match this
                        .db
                        .export_play_history_json()
                        .and_then(|json| Ok(std::fs::write(&dest, json)?))
                    {
                        Ok(()) => this.toast(format!("Exported history to {}", dest.display())),
                        Err(e) => this.toast(format!("Export failed: {e}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn backup_settings_json(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        cx.spawn(async move |this, cx| {
            if let Some(dest) = rfd::AsyncFileDialog::new()
                .set_title("Backup Lokal Settings JSON")
                .set_file_name("lokal-settings-backup.json")
                .add_filter("JSON", &["json"])
                .save_file()
                .await
            {
                let dest = dest.path().to_path_buf();
                let _ = this.update(cx, |this, cx| {
                    match serde_json::to_string_pretty(&settings)
                        .map_err(anyhow::Error::from)
                        .and_then(|json| Ok(std::fs::write(&dest, json)?))
                    {
                        Ok(()) => this.toast(format!("Backed up settings to {}", dest.display())),
                        Err(e) => this.toast(format!("Backup failed: {e}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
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
        cx.spawn(async move |this, cx| {
            if let Some(folder) = rfd::AsyncFileDialog::new()
                .set_title("Select Music Folder for Lokal")
                .pick_folder()
                .await
            {
                let folder = folder.path().to_path_buf();
                let _ = this.update(cx, |this, cx| {
                    if add_music_folder_once(&mut this.music_folders, folder) {
                        let _ = this.db.save_music_folders(&this.music_folders);
                        if this.settings.watch_folders {
                            this.watcher.watch_folders(&this.music_folders);
                        }
                    }
                    this.start_background_scan(cx);
                    cx.notify();
                });
            }
        })
        .detach();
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
            self.sync_remote_library();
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
            self.sync_remote_library();
            self.toast("Removed track from playlist");
        }
        cx.notify();
    }

    pub fn request_or_confirm_delete_playlist(&mut self, cx: &mut Context<Self>) {
        let NavPage::Playlist(ref pl_id) = self.page else {
            return;
        };
        let pl_id = pl_id.clone();
        if self.confirm_delete_playlist_id.as_deref() != Some(pl_id.as_str()) {
            self.confirm_delete_playlist_id = Some(pl_id);
            cx.notify();
            return;
        }
        self.confirm_delete_playlist_id = None;
        if self.db.delete_playlist(&pl_id).is_ok() {
            self.playlists.retain(|p| p.id != pl_id);
            self.sync_remote_library();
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
        let tracks: Vec<Track> = self
            .filtered_tracks
            .iter()
            .filter_map(|&i| self.library.tracks.get(i).cloned())
            .collect();
        cx.spawn(async move |this, cx| {
            if let Some(dest) = rfd::AsyncFileDialog::new()
                .set_title("Export Playlist as M3U8")
                .set_file_name(&default_file)
                .add_filter("M3U8 Playlist", &["m3u8", "m3u"])
                .save_file()
                .await
            {
                let dest = dest.path().to_path_buf();
                let _ = this.update(cx, |this, cx| {
                    let refs: Vec<&Track> = tracks.iter().collect();
                    match export_m3u8(&dest, &pl_name, &refs) {
                        Ok(n) => this.toast(format!("Exported {n} tracks to {}", dest.display())),
                        Err(e) => this.toast(format!("Export failed: {e}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn import_m3u_playlist(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(src) = rfd::AsyncFileDialog::new()
                .set_title("Import M3U / M3U8 Playlist")
                .add_filter("Playlists", &["m3u8", "m3u"])
                .pick_file()
                .await
            {
                let src = src.path().to_path_buf();
                let _ = this.update(cx, |this, cx| {
                    match import_m3u_matching(&src, &this.library) {
                        Ok((name, matched_ids)) => {
                            if matched_ids.is_empty() {
                                this.toast("No library tracks matched paths in that M3U file");
                            } else if let Ok(mut pl) = this.db.create_playlist(&name) {
                                for tid in &matched_ids {
                                    let _ = this.db.add_track_to_playlist(&pl.id, tid);
                                }
                                pl.track_ids = matched_ids.clone();
                                let id = pl.id.clone();
                                this.playlists.insert(0, pl);
                                this.sync_remote_library();
                                this.toast(format!(
                                    "Imported \"{name}\" ({} matched tracks)",
                                    matched_ids.len()
                                ));
                                this.navigate(NavPage::Playlist(id), cx);
                            }
                        }
                        Err(e) => this.toast(format!("M3U import failed: {e}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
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
        let demo_lrc = "[ti:Afterglow Engine Demo]\n[ar:Lokal Native Rust]\n[00:00.50]<00:00.50>Welcome <00:01.20>to <00:01.60>Lokal <00:02.20>Rust <00:02.90>1.1\n[00:04.50]<00:04.50>Native <00:05.10>Symphonia <00:05.90>decoding <00:06.70>at <00:07.10>24-bit / 48 kHz\n[00:08.50]<00:08.50>GPU-accelerated <00:09.60>GPUI <00:10.30>interface <00:11.00>with <00:11.40>zero <00:11.90>Chromium\n[00:13.00]<00:13.00>Try <00:13.50>Lokal <00:13.90>Link <00:14.60>Handoff, <00:15.20>10-Band <00:15.80>EQ, <00:16.40>Radio, <00:17.00>and <00:17.40>Recap\n[00:18.00]<00:18.00>Press <00:18.60>F <00:19.00>Player, <00:19.80>L <00:20.20>Lyrics, <00:21.00>or <00:21.40>V <00:21.90>Visualizer\n";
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
        invalidate_artwork_cache();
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
            self.sync_remote_library();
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
            TextInputTarget::SettingsSearch => Some(&mut self.settings_search),
            TextInputTarget::RemoteDeviceName => Some(&mut self.settings.remote_device_name),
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
            TextInputTarget::AutoEqSearch => Some(&mut self.autoeq_search),
            TextInputTarget::PlaylistFilter => Some(&mut self.playlist_filter_query),
            TextInputTarget::SpotifyCookie => Some(&mut self.settings.spotify_sp_dc),
            TextInputTarget::LastFmUser => Some(&mut self.settings.lastfm_username),
            TextInputTarget::LastFmKey => Some(&mut self.settings.lastfm_api_key),
            TextInputTarget::ListenBrainzUser => Some(&mut self.settings.listenbrainz_username),
            TextInputTarget::YtmCookies => Some(&mut self.settings.ytm_cookies),
            TextInputTarget::SlskdUrl => Some(&mut self.settings.slskd_url),
            TextInputTarget::SlskdKey => Some(&mut self.settings.slskd_api_key),
            TextInputTarget::KouzuKey => Some(&mut self.settings.kouzu_api_key),
            TextInputTarget::MonochromeUrl => Some(&mut self.settings.monochrome_base_url),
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
            self.text_selected_all = false;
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

        // Ctrl+, / Cmd+, opens Settings from anywhere
        if (mods.control || mods.platform) && key == "," {
            self.input_target = TextInputTarget::None;
            self.text_selected_all = false;
            self.navigate(NavPage::Settings, cx);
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
                    self.text_selected_all = false;
                    cx.notify();
                }
                "a" if mods.control || mods.platform => {
                    self.text_selected_all = true;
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
                    self.text_selected_all = false;
                    self.input_target = match target {
                        TextInputTarget::TagTitle => TextInputTarget::TagArtist,
                        TextInputTarget::TagArtist => TextInputTarget::TagAlbum,
                        TextInputTarget::TagAlbum => TextInputTarget::TagGenre,
                        TextInputTarget::TagGenre => TextInputTarget::TagYear,
                        _ => TextInputTarget::TagTitle,
                    };
                    cx.notify();
                }
                "enter" => {
                    self.text_selected_all = false;
                    match target {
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
                        TextInputTarget::RemoteDeviceName => {
                            self.input_target = TextInputTarget::None;
                            if self.settings.remote_device_name.trim().is_empty() {
                                self.settings.remote_device_name = "Lokal Desktop".into();
                            }
                            self.save_settings();
                            self.sync_remote_config();
                            self.toast("Device name updated");
                            cx.notify();
                        }
                        TextInputTarget::SettingsSearch
                        | TextInputTarget::AutoEqSearch
                        | TextInputTarget::PlaylistFilter => {
                            self.input_target = TextInputTarget::None;
                            cx.notify();
                        }
                        TextInputTarget::SpotifyCookie
                        | TextInputTarget::LastFmUser
                        | TextInputTarget::LastFmKey
                        | TextInputTarget::ListenBrainzUser
                        | TextInputTarget::YtmCookies
                        | TextInputTarget::SlskdUrl
                        | TextInputTarget::SlskdKey
                        | TextInputTarget::KouzuKey
                        | TextInputTarget::MonochromeUrl => {
                            self.input_target = TextInputTarget::None;
                            self.save_settings();
                            self.toast("Saved account / source setting locally");
                            cx.notify();
                        }
                        TextInputTarget::TagTitle
                        | TextInputTarget::TagArtist
                        | TextInputTarget::TagAlbum
                        | TextInputTarget::TagGenre
                        | TextInputTarget::TagYear => self.save_edited_tags(cx),
                        TextInputTarget::GlobalSearch => {
                            self.input_target = TextInputTarget::None;
                            self.show_search_history = false;
                            let q = self.search_query.clone();
                            if q.starts_with("http://") || q.starts_with("https://") {
                                self.paste_link_url = q;
                                self.page = NavPage::Online;
                            } else {
                                self.push_search_history(&q);
                                if !matches!(
                                    self.page,
                                    NavPage::Library
                                        | NavPage::Liked
                                        | NavPage::Playlist(_)
                                        | NavPage::SmartPlaylist(_)
                                        | NavPage::Genres
                                        | NavPage::Albums
                                        | NavPage::Artists
                                ) {
                                    self.page = NavPage::Library;
                                    self.recompute_filtered_tracks();
                                }
                            }
                            cx.notify();
                        }
                        TextInputTarget::None => {}
                    }
                }
                "backspace" => {
                    let clear_all = self.text_selected_all || mods.control || mods.platform;
                    self.text_selected_all = false;
                    if let Some(buf) = self.active_text_buffer_mut() {
                        if clear_all {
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
                        let replace_all = self.text_selected_all;
                        self.text_selected_all = false;
                        if let Some(buf) = self.active_text_buffer_mut() {
                            if replace_all {
                                buf.clear();
                            }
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
                                let replace_all = self.text_selected_all;
                                self.text_selected_all = false;
                                if let Some(buf) = self.active_text_buffer_mut() {
                                    if replace_all {
                                        buf.clear();
                                    }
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
                self.text_selected_all = false;
                cx.notify();
            }
            "escape" => {
                if self.context_menu.is_some() || self.show_devices_popover {
                    self.context_menu = None;
                    self.show_devices_popover = false;
                    cx.notify();
                } else if self.fullscreen != FullscreenMode::None {
                    self.fullscreen = FullscreenMode::None;
                    cx.notify();
                } else if self.editing_tags {
                    self.editing_tags = false;
                    self.editing_tags_track_idx = None;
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
            "up" => self.adjust_volume_delta(0.05, cx),
            "down" => self.adjust_volume_delta(-0.05, cx),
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
                self.toggle_shuffle(cx);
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

impl LokalApp {
    pub fn touch_fullscreen_activity(&mut self) {
        self.fs_last_activity = Instant::now();
    }

    pub fn fullscreen_chrome_visible(&self) -> bool {
        self.fullscreen == FullscreenMode::None
            || self.fs_last_activity.elapsed() < Duration::from_millis(3000)
    }

    pub fn toggle_canvas_for_current_track(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        if let Some(pos) = self.settings.disabled_canvas_tracks.iter().position(|id| id == &track.id) {
            self.settings.disabled_canvas_tracks.remove(pos);
            self.toast("Canvas re-enabled for this track");
        } else {
            self.settings.disabled_canvas_tracks.push(track.id);
            self.active_canvas_url = None;
            self.toast("Canvas disabled for this track");
        }
        self.save_settings();
        cx.notify();
    }

    pub fn find_official_music_video(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        if let Some(ref mv) = self.active_music_video {
            open_url_in_os(&mv.url);
            self.toast(format!("Opening music video: {}", mv.title));
            cx.notify();
            return;
        }
        let tid = track.id.clone();
        let title = track.title.clone();
        let artist = track.artist.clone();
        let dur = track.duration_secs;
        let (tx, rx) = mpsc::channel();
        self.video_rx = Some(rx);
        self.toast("Searching for official music video…");
        std::thread::spawn(move || {
            let mv = lokal_core::music_video::find_official_music_video(&title, &artist, dur);
            let _ = tx.send((tid, mv));
        });
        cx.notify();
    }

    pub fn select_discovery_provider(&mut self, prov: lokal_core::discovery::DiscoveryProvider, cx: &mut Context<Self>) {
        self.discovery_provider = prov;
        self.discovery_feed = lokal_core::discovery::load_cached_feed(&self.db, prov);
        cx.notify();
    }

    pub fn refresh_discovery_feed(&mut self, cx: &mut Context<Self>) {
        if self.discovery_loading {
            return;
        }
        let prov = self.discovery_provider;
        let creds = lokal_core::discovery::DiscoveryCredentials {
            listenbrainz_username: self.settings.listenbrainz_username.clone(),
            listenbrainz_token: self.settings.listenbrainz_token.clone(),
            lastfm_username: self.settings.lastfm_username.clone(),
            lastfm_api_key: self.settings.lastfm_api_key.clone(),
            spotify_sp_dc: self.settings.spotify_sp_dc.clone(),
            ytm_cookies: self.settings.ytm_cookies.clone(),
        };
        self.discovery_loading = true;
        let (tx, rx) = mpsc::channel();
        self.discovery_rx = Some(rx);
        std::thread::spawn(move || {
            let feed = lokal_core::discovery::fetch_discovery_feed_network(prov, &creds);
            let _ = tx.send((prov, feed));
        });
        cx.notify();
    }

    pub fn toggle_follow_artist(&mut self, artist: &str, cx: &mut Context<Self>) {
        let key = artist.trim().to_string();
        if key.is_empty() {
            return;
        }
        if let Some(pos) = self.settings.followed_artists.iter().position(|a| a.eq_ignore_ascii_case(&key)) {
            self.settings.followed_artists.remove(pos);
            self.toast(format!("Unfollowed {key}"));
        } else {
            self.settings.followed_artists.push(key.clone());
            self.toast(format!("Following {key}"));
        }
        self.save_settings();
        cx.notify();
    }

    pub fn lookup_online_artist(&mut self, artist_name: String, cx: &mut Context<Self>) {
        if self.catalogue_loading {
            return;
        }
        if let Ok(page) = lokal_core::catalogue::fetch_online_artist_page(
            &self.db,
            &artist_name,
            None,
            Some(&self.settings.lastfm_api_key),
            false,
        ) {
            self.online_artist_page = Some(page);
            cx.notify();
            return;
        }
        self.catalogue_loading = true;
        let lfm_key = self.settings.lastfm_api_key.clone();
        let (tx, rx) = mpsc::channel();
        self.catalogue_artist_rx = Some(rx);
        std::thread::spawn(move || {
            let res = lokal_core::catalogue::fetch_online_artist_page_network(
                &artist_name,
                None,
                if lfm_key.trim().is_empty() { None } else { Some(lfm_key.as_str()) },
            );
            let _ = tx.send(res);
        });
        cx.notify();
    }

    pub fn lookup_online_album(&mut self, title: String, artist: String, cx: &mut Context<Self>) {
        if self.catalogue_loading {
            return;
        }
        self.catalogue_loading = true;
        let (tx, rx) = mpsc::channel();
        self.catalogue_album_rx = Some(rx);
        std::thread::spawn(move || {
            let res = lokal_core::catalogue::fetch_online_album_page_network(&title, &artist, None);
            let _ = tx.send(res);
        });
        cx.notify();
    }

    pub fn handle_track_row_click(&mut self, row_pos: usize, track_idx: usize, ctrl: bool, shift: bool, cx: &mut Context<Self>) {
        if ctrl {
            if !self.selected_track_indices.insert(track_idx) {
                self.selected_track_indices.remove(&track_idx);
            }
            self.last_selected_row = Some(row_pos);
            cx.notify();
            return;
        }
        if shift && let Some(anchor) = self.last_selected_row {
            let (lo, hi) = if anchor <= row_pos { (anchor, row_pos) } else { (row_pos, anchor) };
            for r in lo..=hi {
                if let Some(&ti) = self.filtered_tracks.get(r) {
                    self.selected_track_indices.insert(ti);
                }
            }
            cx.notify();
            return;
        }
        if !self.selected_track_indices.is_empty() {
            self.selected_track_indices.clear();
            self.last_selected_row = None;
        }
        let list = self.filtered_tracks.clone();
        self.play_list(list, row_pos, cx);
    }

    pub fn selection_queue_next(&mut self, cx: &mut Context<Self>) {
        let mut items: Vec<usize> = self.selected_track_indices.iter().copied().collect();
        items.sort_unstable();
        for ti in items.into_iter().rev() {
            self.queue.push_next(ti);
        }
        self.toast(format!("Queued {} track(s) next", self.selected_track_indices.len()));
        self.selected_track_indices.clear();
        cx.notify();
    }

    pub fn selection_queue_append(&mut self, cx: &mut Context<Self>) {
        let mut items: Vec<usize> = self.selected_track_indices.iter().copied().collect();
        items.sort_unstable();
        let n = items.len();
        for ti in items {
            self.queue.push_back(ti);
        }
        self.toast(format!("Added {n} track(s) to queue"));
        self.selected_track_indices.clear();
        cx.notify();
    }

    pub fn selection_add_to_playlist(&mut self, playlist_id: &str, cx: &mut Context<Self>) {
        let items: Vec<usize> = self.selected_track_indices.iter().copied().collect();
        let mut added = 0usize;
        for ti in items {
            if let Some(t) = self.library.tracks.get(ti)
                && self.db.add_track_to_playlist(playlist_id, &t.id).is_ok()
            {
                added += 1;
            }
        }
        self.playlists = self.db.load_playlists().unwrap_or_default();
        self.selected_track_indices.clear();
        self.show_selection_playlist_picker = false;
        self.toast(format!("Added {added} track(s) to playlist"));
        cx.notify();
    }

    pub fn start_batch_canvas_scan(&mut self, cx: &mut Context<Self>) {
        if self.batch_canvas_progress.is_some() {
            return;
        }
        let sp_dc = self.settings.spotify_sp_dc.trim().to_string();
        if sp_dc.is_empty() {
            self.toast("Add your Spotify sp_dc cookie in Settings → Integrations first");
            cx.notify();
            return;
        }
        let missing: Vec<Track> = self
            .library
            .tracks
            .iter()
            .filter(|t| self.db.get_cached_json("motion", &t.id).is_none())
            .take(80)
            .cloned()
            .collect();
        if missing.is_empty() {
            self.toast("All checked tracks already have cached Canvas entries");
            cx.notify();
            return;
        }
        let prog = Arc::new(BatchScanProgress::default());
        prog.total.store(missing.len(), Ordering::Relaxed);
        let prog_bg = Arc::clone(&prog);
        let paths = self.db.paths.clone();
        let (tx, rx) = mpsc::channel();
        self.batch_canvas_progress = Some(prog);
        self.batch_canvas_rx = Some(rx);
        std::thread::spawn(move || {
            let db_bg = LokalDb::open(paths).ok();
            let (mut checked, mut found) = (0usize, 0usize);
            for t in missing {
                if let Some(mc) = lokal_core::motion_art::fetch_spotify_canvas_for_cookie(&t.title, &t.artist, &t.album, &sp_dc) {
                    if let Some(ref db) = db_bg {
                        let json = serde_json::json!({ "url": mc.url, "source": mc.source }).to_string();
                        let _ = db.save_cached_json("motion", &t.id, &json);
                    }
                    found += 1;
                    prog_bg.found.fetch_add(1, Ordering::Relaxed);
                }
                checked += 1;
                prog_bg.checked.fetch_add(1, Ordering::Relaxed);
            }
            prog_bg.done.store(true, Ordering::Release);
            let _ = tx.send((checked, found));
        });
        self.toast("Batch Canvas scanner started…");
        cx.notify();
    }

    pub fn start_batch_video_scan(&mut self, cx: &mut Context<Self>) {
        if self.batch_video_progress.is_some() {
            return;
        }
        let missing: Vec<Track> = self
            .library
            .tracks
            .iter()
            .filter(|t| self.db.get_cached_json("motion", &format!("mv:{}", t.id)).is_none())
            .take(60)
            .cloned()
            .collect();
        if missing.is_empty() {
            self.toast("All checked tracks already have cached music video matches");
            cx.notify();
            return;
        }
        let prog = Arc::new(BatchScanProgress::default());
        prog.total.store(missing.len(), Ordering::Relaxed);
        let prog_bg = Arc::clone(&prog);
        let paths = self.db.paths.clone();
        let (tx, rx) = mpsc::channel();
        self.batch_video_progress = Some(prog);
        self.batch_video_rx = Some(rx);
        std::thread::spawn(move || {
            let db_bg = LokalDb::open(paths).ok();
            let (mut checked, mut found) = (0usize, 0usize);
            for t in missing {
                if let Some(mv) = lokal_core::music_video::find_official_music_video(&t.title, &t.artist, t.duration_secs) {
                    if let Some(ref db) = db_bg {
                        let json = serde_json::json!({ "video_id": mv.video_id, "title": mv.title, "url": mv.url }).to_string();
                        let _ = db.save_cached_json("motion", &format!("mv:{}", t.id), &json);
                    }
                    found += 1;
                    prog_bg.found.fetch_add(1, Ordering::Relaxed);
                }
                checked += 1;
                prog_bg.checked.fetch_add(1, Ordering::Relaxed);
            }
            prog_bg.done.store(true, Ordering::Release);
            let _ = tx.send((checked, found));
        });
        self.toast("Batch Music Video scanner started…");
        cx.notify();
    }

    pub fn create_db_backup_now(&mut self, cx: &mut Context<Self>) {
        match lokal_core::backup::create_database_backup(&self.db.paths) {
            Ok(p) => {
                self.db_backups = lokal_core::backup::list_backups(&self.db.paths);
                self.toast(format!("Backup created: {}", p.file_name().unwrap_or_default().to_string_lossy()));
            }
            Err(e) => self.toast(format!("Backup failed: {e}")),
        }
        cx.notify();
    }

    pub fn restore_db_backup(&mut self, backup_path: PathBuf, cx: &mut Context<Self>) {
        match lokal_core::backup::restore_database_backup(&backup_path, &self.db.paths) {
            Ok(()) => {
                self.confirm_restore_backup = None;
                self.toast("Backup restored — restart Lokal to reload all tables");
            }
            Err(e) => self.toast(format!("Restore failed: {e}")),
        }
        cx.notify();
    }

    pub fn prune_db_backups(&mut self, cx: &mut Context<Self>) {
        lokal_core::backup::prune_old_backups(&self.db.paths, 3);
        self.db_backups = lokal_core::backup::list_backups(&self.db.paths);
        self.toast("Pruned old backups (kept latest 3)");
        cx.notify();
    }

    pub fn run_soulseek_search(&mut self, cx: &mut Context<Self>) {
        let q = self.online_query.trim().to_string();
        if q.is_empty() || self.ext_online_loading {
            return;
        }
        let cfg = lokal_core::soulseek::SlskdConfig {
            base_url: self.settings.slskd_url.clone(),
            api_key: self.settings.slskd_api_key.clone(),
        };
        self.ext_online_loading = true;
        let (tx, rx) = mpsc::channel();
        self.soulseek_rx = Some(rx);
        std::thread::spawn(move || {
            let res = lokal_core::soulseek::search_slskd(&cfg, &q, 30).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        cx.notify();
    }

    pub fn enqueue_soulseek_file(&mut self, file: lokal_core::soulseek::SlskdFileResult, cx: &mut Context<Self>) {
        let cfg = lokal_core::soulseek::SlskdConfig {
            base_url: self.settings.slskd_url.clone(),
            api_key: self.settings.slskd_api_key.clone(),
        };
        let label = file.display_name.clone();
        std::thread::spawn(move || {
            let _ = lokal_core::soulseek::enqueue_slskd_download(&cfg, &file);
        });
        self.toast(format!("Queued Soulseek download: {label}"));
        cx.notify();
    }

    pub fn test_soulseek_connection(&mut self, cx: &mut Context<Self>) {
        if self.slskd_test_rx.is_some() {
            return;
        }
        let cfg = lokal_core::soulseek::SlskdConfig {
            base_url: self.settings.slskd_url.clone(),
            api_key: self.settings.slskd_api_key.clone(),
        };
        let (tx, rx) = mpsc::channel();
        self.slskd_test_rx = Some(rx);
        self.toast("Testing connection to slskd…");
        std::thread::spawn(move || {
            let res = lokal_core::soulseek::check_slskd_status(&cfg).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        cx.notify();
    }

    pub fn run_monochrome_search(&mut self, cx: &mut Context<Self>) {
        let q = self.online_query.trim().to_string();
        if q.is_empty() || self.ext_online_loading {
            return;
        }
        let base = self.settings.monochrome_base_url.clone();
        self.ext_online_loading = true;
        let (tx, rx) = mpsc::channel();
        self.monochrome_rx = Some(rx);
        std::thread::spawn(move || {
            let res = lokal_core::monochrome::search_monochrome(Some(&base), &q).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        cx.notify();
    }

    pub fn pick_morneye_addon(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(file) = rfd::AsyncFileDialog::new()
                .set_title("Install Morneye .sflx / .json Addon Manifest")
                .add_filter("Morneye Addon", &["sflx", "json", "js"])
                .pick_file()
                .await
            {
                let path = file.path().to_path_buf();
                let _ = this.update(cx, |this, cx| {
                    match std::fs::read_to_string(&path) {
                        Ok(raw) => {
                            if let Ok(manifest) = lokal_core::morneye::parse_morneye_manifest(&raw) {
                                let name = manifest.name.clone();
                                this.settings.morneye_addons.retain(|a| a.id != manifest.id);
                                this.settings.morneye_addons.push(lokal_core::settings::MorneyeAddonEntry {
                                    id: manifest.id,
                                    name: manifest.name,
                                    version: manifest.version,
                                    script_path: path.to_string_lossy().into_owned(),
                                    enabled: true,
                                });
                                this.save_settings();
                                this.toast(format!("Installed Morneye addon \"{name}\""));
                            } else {
                                this.toast("Invalid Morneye manifest (expected JSON with id & name)");
                            }
                        }
                        Err(e) => this.toast(format!("Failed to read addon file: {e}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn export_recap_share_card(&mut self, cx: &mut Context<Self>) {
        let rep = &self.recap_report;
        let top_artist = rep.top_artists.first().map(|a| a.name.as_str()).unwrap_or("—");
        let top_track = rep.top_tracks.first().map(|t| t.name.as_str()).unwrap_or("—");
        let text = format!(
            "Lokal Listening Recap ({})\nTotal Time: {:.0} min ({} plays)\nTop Artist: {top_artist}\nTop Track: {top_track}",
            self.recap_period.label(),
            rep.total_minutes,
            rep.total_plays,
        );
        self.copy_to_clipboard(text, "Copied Recap Share Card summary to clipboard", cx);
    }
}

fn open_url_in_os(url: &str) {
    let u = url.to_string();
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(&u).spawn();
        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", &u]).spawn();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open").arg(&u).spawn();
    });
}

fn open_folder_in_os(dir: PathBuf) {
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(&dir).spawn();
        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("explorer").arg(&dir).spawn();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
    });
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
            let harm =
                0.65 * phase_l.sin() + 0.22 * (phase_l * 2.0).sin() + 0.08 * (phase_l * 3.0).sin();
            let harm_r = 0.65 * phase_r.sin()
                + 0.22 * (phase_r * 2.0).sin()
                + 0.08 * (phase_r * 3.0).sin();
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
