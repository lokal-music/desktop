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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: String,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: String,
    pub eq_enabled: bool,
    pub eq_gains: [f32; 10],
    pub playback_speed: f32,
    pub crossfade_secs: f32,
    pub replaygain_enabled: bool,
    pub auto_fetch_lyrics: bool,
    pub watch_folders: bool,
    pub inspector_open: bool,
    pub output_device: Option<String>,
    /// Opt-in ListenBrainz scrobbling (disabled by default; user provides own token).
    pub listenbrainz_enabled: bool,
    pub listenbrainz_token: String,
    /// Opt-in Discord Rich Presence (disabled by default).
    pub discord_rpc_enabled: bool,
    /// Opt-in Phone Remote LAN HTTP server.
    pub remote_server_enabled: bool,
    #[serde(default = "default_remote_port")]
    pub remote_port: u16,
    #[serde(default = "default_download_format")]
    pub download_format: DownloadFormat,
    /// User-installed Eclipse Music / Lokal protocol addons.
    pub installed_addons: Vec<InstalledAddon>,
    pub favorite_stations: Vec<RadioStation>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            volume: 0.85,
            shuffle: false,
            repeat: "off".to_string(),
            eq_enabled: false,
            eq_gains: [0.0; 10],
            playback_speed: 1.0,
            crossfade_secs: 0.0,
            replaygain_enabled: false,
            auto_fetch_lyrics: true,
            watch_folders: true,
            inspector_open: true,
            output_device: None,
            listenbrainz_enabled: false,
            listenbrainz_token: String::new(),
            discord_rpc_enabled: false,
            remote_server_enabled: false,
            remote_port: DEFAULT_REMOTE_PORT,
            download_format: DownloadFormat::Flac,
            installed_addons: Vec::new(),
            favorite_stations: Vec::new(),
        }
    }
}

impl AppSettings {
    const DB_KEY: &'static str = "rust_app_settings_v1";

    pub fn load(db: &LokalDb) -> Self {
        let mut s = db
            .get_setting(Self::DB_KEY)
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default();

        // Respect legacy ListenBrainz token if already saved in Electron Lokal
        if s.listenbrainz_token.is_empty() {
            if let Some(tok) = db.get_setting("listenbrainz_token") {
                if !tok.trim().is_empty() {
                    s.listenbrainz_token = tok;
                }
            }
        }
        s.volume = s.volume.clamp(0.0, 1.0);
        s.playback_speed = s.playback_speed.clamp(0.5, 2.0);
        s.crossfade_secs = s.crossfade_secs.clamp(0.0, 12.0);
        s
    }

    pub fn save(&self, db: &LokalDb) {
        if let Ok(json) = serde_json::to_string(self) {
            let _ = db.set_setting(Self::DB_KEY, &json);
        }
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
