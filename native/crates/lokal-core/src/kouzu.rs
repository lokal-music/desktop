//! Kouzu (Muzo Data) lossless FLAC stream resolver (1:1 `electron/online/kouzu.js`).

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

const KOUZU_BASE: &str = "https://data.kouzu.in";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlacStreamInfo {
    pub sample_rate: u32,
    pub bit_depth: u8,
    pub channels: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KouzuStream {
    pub url: String,
    pub codec: String,
    pub lossless: bool,
}

pub fn normalize_api_key(raw: &str) -> Option<String> {
    let stripped = raw.trim();
    let no_bearer = if stripped.len() >= 7 && stripped[..7].eq_ignore_ascii_case("bearer ") {
        stripped[7..].trim()
    } else {
        stripped
    };
    if no_bearer.is_empty()
        || no_bearer.len() > 512
        || no_bearer.chars().any(|c| c.is_whitespace())
    {
        return None;
    }
    Some(no_bearer.to_string())
}

pub fn parse_flac_streaminfo(bytes: &[u8]) -> Option<FlacStreamInfo> {
    if bytes.len() < 26 || &bytes[0..4] != b"fLaC" {
        return None;
    }
    if (bytes[4] & 0x7F) != 0 {
        return None;
    }
    let block_len = ((bytes[5] as usize) << 16) | ((bytes[6] as usize) << 8) | (bytes[7] as usize);
    if block_len < 34 {
        return None;
    }
    let sample_rate = ((bytes[18] as u32) << 12) | ((bytes[19] as u32) << 4) | ((bytes[20] as u32 & 0xF0) >> 4);
    let channels = ((bytes[20] & 0x0E) >> 1) + 1;
    let bit_depth = (((bytes[20] & 0x01) << 4) | ((bytes[21] & 0xF0) >> 4)) + 1;
    if !(8_000..=768_000).contains(&sample_rate) || !(8..=64).contains(&bit_depth) || !(1..=8).contains(&channels) {
        return None;
    }
    Some(FlacStreamInfo {
        sample_rate,
        bit_depth,
        channels,
    })
}

pub fn resolve_kouzu_lossless_stream(video_id: &str, api_key: &str) -> Result<KouzuStream> {
    let key = normalize_api_key(api_key).ok_or_else(|| anyhow!("Invalid or missing Kouzu API key"))?;
    let id = video_id.trim();
    if id.len() != 11 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(anyhow!("Invalid 11-character YouTube video ID for Kouzu"));
    }
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .new_agent();
    let url = format!("{KOUZU_BASE}/api/v1/stream/lossless?id={id}");
    let mut resp = agent
        .get(&url)
        .header("Authorization", &format!("Bearer {key}"))
        .header("Accept", "application/json")
        .call()
        .map_err(|e| anyhow!("Kouzu stream request failed: {e}"))?;
    let body: Value = resp.body_mut().read_json()?;
    if let Some(stream_url) = body
        .get("url")
        .or_else(|| body.pointer("/data/url"))
        .and_then(|v| v.as_str())
        .filter(|s| s.starts_with("https://"))
    {
        return Ok(KouzuStream {
            url: stream_url.to_string(),
            codec: "FLAC".into(),
            lossless: true,
        });
    }
    Err(anyhow!("Track is not yet cached in Kouzu lossless catalogue"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_bearer_key_and_parses_flac_header() {
        assert_eq!(normalize_api_key("Bearer abc123").as_deref(), Some("abc123"));
        assert_eq!(normalize_api_key("bad key with space"), None);
        let mut header = vec![0u8; 26];
        header[0..4].copy_from_slice(b"fLaC");
        header[4] = 0; // STREAMINFO
        header[7] = 34; // block length 34
        // 44100 Hz = 0x0AC44 -> bytes 18=0x0A, 19=0xC4, 20 upper=0x4
        // 2 ch (val 1 -> 0b001), 16-bit (val 15 -> 0b01111)
        header[18] = 0x0A;
        header[19] = 0xC4;
        header[20] = 0x42; // 0100 | 0010 | 0
        header[21] = 0xF0; // 1111 | 0000
        let info = parse_flac_streaminfo(&header).expect("valid streaminfo");
        assert_eq!(info.sample_rate, 44_100);
        assert_eq!(info.channels, 2);
        assert_eq!(info.bit_depth, 16);
    }
}
