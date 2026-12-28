use crate::db::LokalDb;
use crate::model::RepeatMode;
use crate::online::{DownloadFormat, InstalledAddon};
use crate::remote_server::DEFAULT_REMOTE_PORT;
use serde::{Deserialize, Serialize};

fn default_remote_port() -> u16 {
    DEFAULT_REMOTE_PORT
}

fn default_download_format() -> DownloadFormat {
    DownloadFormat::Flac
}

fn default_sidebar_width() -> f32 {
    244.0
}

fn default_inspector_width() -> f32 {
    316.0
}

fn default_player_visualizer() -> String {
    "waveform".to_string()
}

fn default_player_bar_surface() -> String {
    "glass".to_string()
}

fn default_true() -> bool {
    true
}

pub fn default_device_name() -> String {
    for var in ["HOSTNAME", "COMPUTERNAME", "USER", "USERNAME"] {
        if let Ok(v) = std::env::var(var) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return format!("Lokal ({trimmed})");
            }
        }
    }
    "Lokal Desktop".to_string()
}

pub fn generate_pairing_pin() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(123456);
    let mix = nanos
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let code = (mix >> 16) % 900_000 + 100_000;
    format!("{code:06}")
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RadioApiSpec {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub station: Option<String>,
    #[serde(rename = "match", default)]
    pub match_expr: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadioStation {
    pub id: String,
    pub name: String,
    pub stream_url: String,
    pub homepage: Option<String>,
    pub favicon: Option<String>,
    pub country: String,
    pub tags: String,
    pub codec: String,
    pub bitrate: u32,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub country_code: Option<String>,
    #[serde(default)]
    pub lossless: bool,
    #[serde(default)]
    pub api: Option<RadioApiSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MorneyeAddonEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub script_path: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: String,
    /// Optional accent swatch override ("lime", "violet", "cyan", "coral", "emerald", "rose", "amber").
    pub accent_override: Option<String>,
    #[serde(default = "default_true")]
    pub dynamic_backdrop: bool,
    #[serde(default = "default_true")]
    pub show_home_greeting: bool,
    pub compact_density: bool,
    /// Opt-in performance telemetry chip in top bar (default false for clean consumer look).
    pub show_telemetry: bool,

    pub volume: f32,
    pub volume_boost_enabled: bool,
    pub shuffle: bool,
    pub repeat: String,
    pub eq_enabled: bool,
    pub eq_gains: [f32; 10],
    pub playback_speed: f32,
    pub crossfade_secs: f32,
    pub replaygain_enabled: bool,
    pub autoplay_similar: bool,

    #[serde(default = "default_true")]
    pub auto_fetch_lyrics: bool,
    #[serde(default = "default_true")]
    pub word_by_word_lyrics: bool,
    pub lyrics_offset_ms: i32,

    #[serde(default = "default_true")]
    pub watch_folders: bool,
    #[serde(default = "default_true")]
    pub inspector_open: bool,
    pub output_device: Option<String>,

    /// Opt-in ListenBrainz scrobbling (disabled by default; user provides own token).
    pub listenbrainz_enabled: bool,
    pub listenbrainz_token: String,
    /// Opt-in Discord Rich Presence (disabled by default).
    pub discord_rpc_enabled: bool,
    #[serde(default = "default_true")]
    pub discord_hide_when_paused: bool,

    /// Opt-in Lokal Link v2 / Phone Remote LAN server.
    pub remote_server_enabled: bool,
    #[serde(default = "default_remote_port")]
    pub remote_port: u16,
    #[serde(default = "default_device_name")]
    pub remote_device_name: String,
    pub remote_require_pin: bool,
    #[serde(default = "generate_pairing_pin")]
    pub remote_pin: String,

    #[serde(default = "default_download_format")]
    pub download_format: DownloadFormat,
    pub download_folder: Option<String>,
    pub min_track_duration_secs: u32,

    /// User-installed Eclipse Music / Lokal protocol addons.
    pub installed_addons: Vec<InstalledAddon>,
    pub favorite_stations: Vec<RadioStation>,

    // Electron 22.0 parity UI & DSP preferences
    pub sidebar_collapsed: bool,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default = "default_inspector_width")]
    pub inspector_width: f32,
    pub autoeq_profile_id: Option<String>,
    #[serde(default = "default_player_visualizer")]
    pub player_visualizer_mode: String,
    #[serde(default = "default_player_bar_surface")]
    pub player_bar_surface: String,
    pub performance_mode: bool,
    pub auto_show_fullscreen_lyrics: bool,
    #[serde(default = "default_true")]
    pub fullscreen_track_details: bool,
    pub wasapi_exclusive: bool,
    pub automix_enabled: bool,
    pub search_history: Vec<String>,
    pub pinned_playlists: Vec<String>,
    pub keep_comma_artists: Vec<String>,
    pub flow_mood: String,
    pub flow_tuner: crate::flow::FlowTuner,
    pub onboarding_completed: bool,

    // Wave 5 opt-in accounts, addons & sources (never committed; stored in lokal.db only)
    pub listenbrainz_username: String,
    pub lastfm_username: String,
    pub lastfm_api_key: String,
    pub spotify_sp_dc: String,
    pub ytm_cookies: String,
    pub slskd_url: String,
    pub slskd_api_key: String,
    pub kouzu_api_key: String,
    pub monochrome_base_url: String,
    pub followed_artists: Vec<String>,
    #[serde(default)]
    pub followed_artists_ready: bool,
    #[serde(default)]
    pub apple_music_user_token: String,
    pub disabled_canvas_tracks: Vec<String>,
    pub morneye_addons: Vec<MorneyeAddonEntry>,

    // Wave 10: Albums & Artists persisted view preferences (1:1 Electron)
    #[serde(default = "default_album_sort_mode")]
    pub album_sort_mode: String,
    #[serde(default = "default_true")]
    pub album_show_albums: bool,
    #[serde(default = "default_true")]
    pub album_show_eps: bool,
    #[serde(default = "default_true")]
    pub album_show_singles: bool,
    #[serde(default = "default_artist_sort_mode")]
    pub artist_sort_mode: String,
    #[serde(default = "default_artist_density")]
    pub artist_density: String,
    #[serde(default)]
    pub artist_followed_only: bool,
    #[serde(default)]
    pub artist_main_only: bool,
}

fn default_album_sort_mode() -> String {
    "default".to_string()
}

fn default_artist_sort_mode() -> String {
    "name".to_string()
}

fn default_artist_density() -> String {
    "grid".to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            accent_override: None,
            dynamic_backdrop: true,
            show_home_greeting: false,
            compact_density: false,
            show_telemetry: false,
            volume: 0.85,
            volume_boost_enabled: false,
            shuffle: false,
            repeat: "off".to_string(),
            eq_enabled: false,
            eq_gains: [0.0; 10],
            playback_speed: 1.0,
            crossfade_secs: 0.0,
            replaygain_enabled: false,
            autoplay_similar: false,
            auto_fetch_lyrics: true,
            word_by_word_lyrics: true,
            lyrics_offset_ms: 0,
            watch_folders: true,
            inspector_open: false,
            output_device: None,
            listenbrainz_enabled: false,
            listenbrainz_token: String::new(),
            discord_rpc_enabled: false,
            discord_hide_when_paused: true,
            remote_server_enabled: false,
            remote_port: DEFAULT_REMOTE_PORT,
            remote_device_name: default_device_name(),
            remote_require_pin: false,
            remote_pin: generate_pairing_pin(),
            download_format: DownloadFormat::Flac,
            download_folder: None,
            min_track_duration_secs: 0,
            installed_addons: Vec::new(),
            favorite_stations: Vec::new(),
            sidebar_collapsed: false,
            sidebar_width: default_sidebar_width(),
            inspector_width: default_inspector_width(),
            autoeq_profile_id: None,
            player_visualizer_mode: default_player_visualizer(),
            player_bar_surface: default_player_bar_surface(),
            performance_mode: false,
            auto_show_fullscreen_lyrics: false,
            fullscreen_track_details: true,
            wasapi_exclusive: false,
            automix_enabled: false,
            search_history: Vec::new(),
            pinned_playlists: Vec::new(),
            keep_comma_artists: Vec::new(),
            flow_mood: "flow".to_string(),
            flow_tuner: crate::flow::FlowTuner::default(),
            onboarding_completed: true,
            listenbrainz_username: String::new(),
            lastfm_username: String::new(),
            lastfm_api_key: String::new(),
            spotify_sp_dc: String::new(),
            ytm_cookies: String::new(),
            slskd_url: "http://127.0.0.1:5030".to_string(),
            slskd_api_key: String::new(),
            kouzu_api_key: String::new(),
            monochrome_base_url: "https://api.monochrome.tf".to_string(),
            followed_artists: Vec::new(),
            followed_artists_ready: false,
            apple_music_user_token: String::new(),
            disabled_canvas_tracks: Vec::new(),
            morneye_addons: Vec::new(),
            album_sort_mode: default_album_sort_mode(),
            album_show_albums: true,
            album_show_eps: true,
            album_show_singles: true,
            artist_sort_mode: default_artist_sort_mode(),
            artist_density: default_artist_density(),
            artist_followed_only: false,
            artist_main_only: false,
        }
    }
}

impl AppSettings {
    const DB_KEY: &'static str = "rust_app_settings_v1";

    pub fn load(db: &LokalDb) -> Self {
        let had_rust_settings = db.get_setting(Self::DB_KEY).is_some();
        let mut s = db
            .get_setting(Self::DB_KEY)
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default();

        // Seed defaults directly from Electron's `settings` table on first attach
        if !had_rust_settings {
            if let Some(t) = db.get_setting("theme") {
                if !t.trim().is_empty() {
                    s.theme = t;
                }
            }
            if let Some(g) = db.get_setting("home_greeting") {
                s.show_home_greeting = g == "1" || g.eq_ignore_ascii_case("true");
            }
            if let Some(b) = db.get_setting("artwork_backdrop") {
                s.dynamic_backdrop = b != "0" && !b.eq_ignore_ascii_case("false");
            }
            if let Some(surf) = db.get_setting("player_bar_surface") {
                if matches!(surf.as_str(), "off" | "glass" | "mica" | "acrylic") {
                    s.player_bar_surface = surf;
                }
            } else if let Some(glass) = db.get_setting("glass_player_bar") {
                s.player_bar_surface = if glass == "0" { "off" } else { "glass" }.to_string();
            }
            if let Some(acc) = db.get_setting("accent_color") {
                let trimmed = acc.trim();
                if !trimmed.is_empty() && trimmed != "default" {
                    s.accent_override = Some(trimmed.to_string());
                }
            }
            if let Some(pr) = db.get_setting("phone_remote_enabled") {
                s.remote_server_enabled = pr == "1" || pr.eq_ignore_ascii_case("true");
            }
        }

        // Seed followed artists & Apple Music user token from Electron's `settings` table
        if s.followed_artists.is_empty() && !s.followed_artists_ready {
            if let Some(raw_fa) = db.get_setting("followed_artists") {
                if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw_fa) {
                    if !list.is_empty() {
                        s.followed_artists = list;
                    }
                }
            }
            if let Some(ready) = db.get_setting("followed_artists_ready") {
                s.followed_artists_ready = ready == "1" || ready.eq_ignore_ascii_case("true");
            }
        }
        if s.apple_music_user_token.is_empty() {
            if let Some(tok) = db.get_setting("apple_music_user_token") {
                if !tok.trim().is_empty() {
                    s.apple_music_user_token = tok;
                }
            }
        }

        // Respect legacy ListenBrainz token if already saved in Electron Lokal
        if s.listenbrainz_token.is_empty() {
            if let Some(tok) = db.get_setting("listenbrainz_token") {
                if !tok.trim().is_empty() {
                    s.listenbrainz_token = tok;
                }
            }
        }
        let max_vol = if s.volume_boost_enabled { 1.5 } else { 1.0 };
        s.volume = s.volume.clamp(0.0, max_vol);
        s.playback_speed = s.playback_speed.clamp(0.5, 2.0);
        s.crossfade_secs = s.crossfade_secs.clamp(0.0, 12.0);
        s.lyrics_offset_ms = s.lyrics_offset_ms.clamp(-5000, 5000);
        if s.remote_device_name.trim().is_empty() {
            s.remote_device_name = default_device_name();
        }
        if s.remote_pin.len() != 6 || !s.remote_pin.chars().all(|c| c.is_ascii_digit()) {
            s.remote_pin = generate_pairing_pin();
        }
        s
    }

    pub fn save(&self, db: &LokalDb) {
        if let Ok(json) = serde_json::to_string(self) {
            let _ = db.set_setting(Self::DB_KEY, &json);
        }
        if let Ok(fa_json) = serde_json::to_string(&self.followed_artists) {
            let _ = db.set_setting("followed_artists", &fa_json);
        }
        if self.followed_artists_ready {
            let _ = db.set_setting("followed_artists_ready", "1");
        }
        if !self.apple_music_user_token.trim().is_empty() {
            let _ = db.set_setting("apple_music_user_token", self.apple_music_user_token.trim());
        }
    }

    pub fn max_volume(&self) -> f32 {
        if self.volume_boost_enabled { 1.5 } else { 1.0 }
    }

    pub fn repeat_mode(&self) -> RepeatMode {
        match self.repeat.as_str() {
            "all" => RepeatMode::All,
            "one" => RepeatMode::One,
            _ => RepeatMode::Off,
        }
    }

    pub fn set_repeat_mode(&mut self, mode: RepeatMode) {
        self.repeat = match mode {
            RepeatMode::Off => "off",
            RepeatMode::All => "all",
            RepeatMode::One => "one",
        }
        .to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_defaults_from_electron_settings_table() {
        let db = LokalDb::open_in_memory().expect("in-mem db");
        db.set_setting("theme", "midnight").unwrap();
        db.set_setting("home_greeting", "0").unwrap();
        db.set_setting("artwork_backdrop", "1").unwrap();
        db.set_setting("player_bar_surface", "glass").unwrap();
        db.set_setting("accent_color", "blue").unwrap();

        let s = AppSettings::load(&db);
        assert_eq!(s.theme, "midnight");
        assert!(!s.show_home_greeting);
        assert!(s.dynamic_backdrop);
        assert_eq!(s.player_bar_surface, "glass");
        assert_eq!(s.accent_override.as_deref(), Some("blue"));
    }
}
