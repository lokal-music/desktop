//! Monochrome apiv2 online lossless source client (`electron/online/monochrome.js`).

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

const DEFAULT_API_BASE: &str = "https://monochrome.tf";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonochromeTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: f64,
    pub quality: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .new_agent()
}

pub fn search_monochrome(api_base: Option<&str>, query: &str) -> Result<Vec<MonochromeTrack>> {
    let base = api_base.unwrap_or(DEFAULT_API_BASE).trim_end_matches('/');
    let mut enc = String::new();
    for b in query.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => enc.push(b as char),
            b' ' => enc.push_str("%20"),
            _ => enc.push_str(&format!("%{b:02X}")),
        }
    }
    let url = format!("{base}/search/?s={enc}");
    let mut resp = agent()
        .get(&url)
        .header("Accept", "application/json")
        .call()
        .map_err(|e| anyhow!("Monochrome search failed: {e}"))?;
    let body: Value = resp.body_mut().read_json()?;
    let items = body
        .pointer("/data/items")
        .or_else(|| body.get("items"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    Ok(items
        .into_iter()
        .take(25)
        .filter_map(|it| {
            let id = it
                .get("id")
                .map(|v| v.to_string().trim_matches('"').to_string())?;
            let title = it.get("title")?.as_str()?.to_string();
            let artist = it
                .pointer("/artist/name")
                .or_else(|| it.get("artist"))
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown Artist")
                .to_string();
            let album = it
                .pointer("/album/title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let duration_secs = it.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let quality = it
                .get("audioQuality")
                .and_then(|v| v.as_str())
                .unwrap_or("LOSSLESS")
                .to_string();
            Some(MonochromeTrack {
                id,
                title,
                artist,
                album,
                duration_secs,
                quality,
            })
        })
        .collect())
}
