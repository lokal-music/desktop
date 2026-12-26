//! Soulseek P2P search & download client via local/remote `slskd` REST API.
//! 1:1 port of `electron/download/slskd.js`.

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlskdConfig {
    pub base_url: String,
    pub api_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlskdFileResult {
    pub username: String,
    pub filename: String,
    pub display_name: String,
    pub size_bytes: u64,
    pub bitrate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub sample_rate: Option<u32>,
    pub is_lossless: bool,
    pub quality_label: String,
    pub free_upload_slots: bool,
    pub upload_speed: u64,
}

const LOSSLESS_EXTS: &[&str] = &["flac", "wav", "aif", "aiff", "alac", "ape", "wv", "dsf"];
const AUDIO_EXTS: &[&str] = &[
    "flac", "mp3", "m4a", "aac", "ogg", "oga", "opus", "wav", "aif", "aiff", "alac", "ape", "wv",
    "dsf",
];

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .new_agent()
}

pub fn ext_of(filename: &str) -> String {
    filename
        .rsplit('.')
        .next()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn is_lossless_file(filename: &str, bitrate: Option<u32>, bit_depth: Option<u32>) -> bool {
    let ext = ext_of(filename);
    if LOSSLESS_EXTS.contains(&ext.as_str()) {
        return true;
    }
    if ext == "m4a" {
        return bit_depth.is_some() || bitrate.unwrap_or(0) > 500;
    }
    false
}

pub fn format_quality_label(
    filename: &str,
    bitrate: Option<u32>,
    bit_depth: Option<u32>,
    sample_rate: Option<u32>,
) -> String {
    let ext = ext_of(filename).to_ascii_uppercase();
    if is_lossless_file(filename, bitrate, bit_depth) {
        let mut parts = vec![if ext == "M4A" { "ALAC".into() } else { ext }];
        if let Some(d) = bit_depth {
            parts.push(format!("{d}-bit"));
        }
        if let Some(sr) = sample_rate {
            parts.push(format!("{:.1} kHz", sr as f64 / 1000.0));
        }
        parts.join(" ")
    } else if let Some(br) = bitrate {
        format!("{ext} {br} kbps")
    } else {
        ext
    }
}

pub fn check_slskd_status(cfg: &SlskdConfig) -> Result<bool> {
    let url = format!("{}/api/v0/application", cfg.base_url.trim_end_matches('/'));
    let mut resp = agent()
        .get(&url)
        .header("X-API-Key", &cfg.api_key)
        .call()
        .map_err(|e| anyhow!("Cannot reach slskd: {e}"))?;
    let val: Value = resp.body_mut().read_json()?;
    let logged_in = val
        .pointer("/server/isLoggedIn")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Ok(logged_in)
}

pub fn search_slskd(cfg: &SlskdConfig, query: &str, max_results: usize) -> Result<Vec<SlskdFileResult>> {
    let base = cfg.base_url.trim_end_matches('/');
    let search_id = uuid::Uuid::new_v4().to_string();
    let payload = json!({
        "id": search_id,
        "searchText": query,
        "filterResponses": true,
        "maximumPeerQueueLength": 100,
        "minimumPeerUploadSpeed": 0,
        "minimumResponseFileCount": 1,
        "responseLimit": 40,
        "searchTimeout": 8000,
    });

    agent()
        .post(&format!("{base}/api/v0/searches"))
        .header("X-API-Key", &cfg.api_key)
        .send_json(&payload)
        .map_err(|e| anyhow!("slskd search failed: {e}"))?;

    // Brief wait so peers can respond before polling results.
    std::thread::sleep(Duration::from_millis(2600));

    let mut resp = agent()
        .get(&format!("{base}/api/v0/searches/{search_id}/responses"))
        .header("X-API-Key", &cfg.api_key)
        .call()
        .map_err(|e| anyhow!("slskd responses failed: {e}"))?;
    let responses: Vec<Value> = resp.body_mut().read_json().unwrap_or_default();

    let mut out = Vec::new();
    for r in responses {
        let username = r.get("username").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let has_slot = r.get("hasFreeUploadSlot").and_then(|v| v.as_bool()).unwrap_or(false);
        let speed = r.get("uploadSpeed").and_then(|v| v.as_u64()).unwrap_or(0);
        let Some(files) = r.get("files").and_then(|v| v.as_array()) else {
            continue;
        };
        for f in files {
            let filename = f.get("filename").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let ext = ext_of(&filename);
            if !AUDIO_EXTS.contains(&ext.as_str()) {
                continue;
            }
            let size_bytes = f.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            let bitrate = f.get("bitRate").and_then(|v| v.as_u64()).map(|n| n as u32);
            let bit_depth = f.get("bitDepth").and_then(|v| v.as_u64()).map(|n| n as u32);
            let sample_rate = f.get("sampleRate").and_then(|v| v.as_u64()).map(|n| n as u32);
            let display_name = filename
                .split(['\\', '/'])
                .next_back()
                .unwrap_or(&filename)
                .to_string();
            let is_lossless = is_lossless_file(&filename, bitrate, bit_depth);
            let quality_label = format_quality_label(&filename, bitrate, bit_depth, sample_rate);
            out.push(SlskdFileResult {
                username: username.clone(),
                filename,
                display_name,
                size_bytes,
                bitrate,
                bit_depth,
                sample_rate,
                is_lossless,
                quality_label,
                free_upload_slots: has_slot,
                upload_speed: speed,
            });
        }
    }

    // Rank lossless + free slot + fast uploader first.
    out.sort_by(|a, b| {
        b.is_lossless
            .cmp(&a.is_lossless)
            .then_with(|| b.free_upload_slots.cmp(&a.free_upload_slots))
            .then_with(|| b.bitrate.unwrap_or(0).cmp(&a.bitrate.unwrap_or(0)))
            .then_with(|| b.upload_speed.cmp(&a.upload_speed))
    });
    out.truncate(max_results);
    Ok(out)
}

pub fn enqueue_slskd_download(cfg: &SlskdConfig, file: &SlskdFileResult) -> Result<()> {
    let base = cfg.base_url.trim_end_matches('/');
    let url = format!("{base}/api/v0/transfers/downloads/{}", file.username);
    let body = json!([{ "filename": file.filename, "size": file.size_bytes }]);
    agent()
        .post(&url)
        .header("X-API-Key", &cfg.api_key)
        .send_json(&body)
        .map_err(|e| anyhow!("slskd download enqueue failed: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_flac_alac_and_mp3_accurately() {
        assert!(is_lossless_file("Artist\\01 Song.flac", None, None));
        assert!(is_lossless_file("Artist\\01 Song.m4a", Some(900), Some(16)));
        assert!(!is_lossless_file("Artist\\01 Song.m4a", Some(256), None));
        assert_eq!(
            format_quality_label("song.flac", None, Some(24), Some(96000)),
            "FLAC 24-bit 96.0 kHz"
        );
    }
}
