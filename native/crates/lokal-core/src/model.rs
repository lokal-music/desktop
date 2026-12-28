use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QualityTier {
    Atmos,
    HiRes,
    Lossless,
    High,
    Low,
    Suspect,
    Unknown,
}

impl QualityTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Atmos => "ATMOS",
            Self::HiRes => "HI-RES",
            Self::Lossless => "LOSSLESS",
            Self::High => "HIGH",
            Self::Low => "LOW",
            Self::Suspect => "SUSPECT",
            Self::Unknown => "AUDIO",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            Self::Atmos => 6,
            Self::HiRes => 5,
            Self::Lossless => 4,
            Self::High => 3,
            Self::Low => 2,
            Self::Suspect => 1,
            Self::Unknown => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const DEFAULT_ACCENT: Self = Self {
        r: 124,
        g: 106,
        b: 255,
    };

    pub fn to_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub file_path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub track_num: Option<u32>,
    pub disc_num: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    pub duration_secs: f64,
    pub artwork_path: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub codec: Option<String>,
    pub lossless: bool,
    pub atmos_verified: bool,
    pub spectral_verdict: Option<String>,
    pub play_count: u32,
    pub liked: bool,
    pub added_at: i64,
    pub quality_tier: QualityTier,
}

impl Track {
    pub fn classify_quality(
        codec: Option<&str>,
        lossless: bool,
        sample_rate: Option<u32>,
        bit_depth: Option<u32>,
        bitrate_kbps: Option<u32>,
        atmos_verified: bool,
        spectral_verdict: Option<&str>,
    ) -> QualityTier {
        if atmos_verified {
            return QualityTier::Atmos;
        }
        if let Some(v) = spectral_verdict {
            if v.eq_ignore_ascii_case("suspect") || v.eq_ignore_ascii_case("upscaled") {
                return QualityTier::Suspect;
            }
        }
        if lossless {
            let sr = sample_rate.unwrap_or(44_100);
            let bd = bit_depth.unwrap_or(16);
            if sr > 48_000 || bd > 16 {
                return QualityTier::HiRes;
            }
            return QualityTier::Lossless;
        }
        if let Some(br) = bitrate_kbps {
            let is_opus_vorbis = codec
                .map(|c| {
                    let lc = c.to_ascii_lowercase();
                    lc.contains("opus") || lc.contains("vorbis")
                })
                .unwrap_or(false);
            let high_threshold = if is_opus_vorbis { 160 } else { 256 };
            if br >= high_threshold {
                return QualityTier::High;
            }
            if br > 0 {
                return QualityTier::Low;
            }
        }
        QualityTier::Unknown
    }

    pub fn format_summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(ref c) = self.codec {
            if !c.is_empty() {
                parts.push(c.to_uppercase());
            }
        }
        if let Some(bd) = self.bit_depth {
            if bd > 0 {
                parts.push(format!("{bd}-bit"));
            }
        }
        if let Some(sr) = self.sample_rate {
            if sr > 0 {
                if sr % 1000 == 0 {
                    parts.push(format!("{} kHz", sr / 1000));
                } else {
                    parts.push(format!("{:.1} kHz", sr as f64 / 1000.0));
                }
            }
        }
        if let Some(br) = self.bitrate_kbps {
            if br > 0 {
                parts.push(format!("{br} kbps"));
            }
        }
        if parts.is_empty() {
            "Local Audio".to_string()
        } else {
            parts.join(" · ")
        }
    }

    pub fn exists_on_disk(&self) -> bool {
        !self.file_path.is_empty()
            && !self.file_path.starts_with("http://")
            && !self.file_path.starts_with("https://")
            && PathBuf::from(&self.file_path).exists()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseKind {
    Album,
    Ep,
    Single,
}

impl ReleaseKind {
    pub fn classify(track_count: usize, total_duration_secs: f64) -> Self {
        if track_count <= 1 {
            Self::Single
        } else if track_count <= 6 && total_duration_secs < 1800.0 {
            Self::Ep
        } else {
            Self::Album
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Album => "Albums",
            Self::Ep => "EPs",
            Self::Single => "Singles",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AlbumSummary {
    pub name: String,
    pub artist: String,
    pub year: Option<i32>,
    pub artwork_path: Option<String>,
    pub track_indices: Vec<usize>,
    pub total_duration_secs: f64,
    pub best_quality: QualityTier,
    pub release_kind: ReleaseKind,
    pub added_at: i64,
}

#[derive(Debug, Clone)]
pub struct ArtistSummary {
    pub name: String,
    pub track_indices: Vec<usize>,
    pub album_count: usize,
    pub artwork_path: Option<String>,
    pub total_plays: u32,
    pub is_main_artist: bool,
    pub latest_added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub cover_path: Option<String>,
    pub smart_rules: Option<String>,
    pub sync_url: Option<String>,
    pub sync_platform: Option<String>,
    pub synced_at: Option<i64>,
    pub track_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct MixCard {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub track_indices: Vec<usize>,
    pub collage_artworks: Vec<String>,
    pub accent_rgb: RgbColor,
}

#[derive(Debug, Clone, Default)]
pub struct LibraryStats {
    pub total_tracks: usize,
    pub total_albums: usize,
    pub total_artists: usize,
    pub total_duration_secs: f64,
    pub atmos_count: usize,
    pub hires_count: usize,
    pub lossless_count: usize,
    pub high_count: usize,
    pub low_count: usize,
    pub suspect_count: usize,
    pub unknown_count: usize,
    pub liked_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStatus {
    Stopped,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioPipelineInfo {
    pub device_name: String,
    pub source_codec: String,
    pub source_sample_rate: u32,
    pub source_bit_depth: Option<u32>,
    pub source_channels: u16,
    pub output_sample_rate: u32,
    pub output_channels: u16,
    pub resampled: bool,
    pub eq_active: bool,
    pub volume_attenuated: bool,
    pub buffer_fill_pct: u8,
}

impl Default for AudioPipelineInfo {
    fn default() -> Self {
        Self {
            device_name: "System Default".to_string(),
            source_codec: "—".to_string(),
            source_sample_rate: 0,
            source_bit_depth: None,
            source_channels: 2,
            output_sample_rate: 48_000,
            output_channels: 2,
            resampled: false,
            eq_active: false,
            volume_attenuated: false,
            buffer_fill_pct: 0,
        }
    }
}

impl AudioPipelineInfo {
    /// Honest signal path description — never claims bit-perfect if DSP,
    /// resampling, volume attenuation, or OS mixing is active.
    pub fn path_verdict(&self) -> &'static str {
        if self.source_sample_rate == 0 {
            "IDLE"
        } else if self.eq_active {
            "DSP ACTIVE (10-BAND EQ)"
        } else if self.resampled {
            "RESAMPLED TO OUTPUT RATE"
        } else if self.volume_attenuated {
            "NATIVE RATE · OS MIXER (GAIN SCALED)"
        } else {
            "NATIVE RATE · OS MIXER (DIRECT PCM)"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricWord {
    pub start_secs: f64,
    pub end_secs: Option<f64>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricLine {
    pub time_secs: Option<f64>,
    pub text: String,
    pub words: Vec<LyricWord>,
    pub is_background: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsDocument {
    pub source: String,
    pub synced: bool,
    pub word_synced: bool,
    pub lines: Vec<LyricLine>,
}

pub fn format_duration(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".to_string();
    }
    let total = secs.floor() as u64;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let rem = total % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{rem:02}")
    } else {
        format!("{mins}:{rem:02}")
    }
}
