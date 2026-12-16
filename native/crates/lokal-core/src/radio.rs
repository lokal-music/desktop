use crate::settings::RadioStation;
use anyhow::Result;
use serde::Deserialize;

const RADIO_MIRRORS: &[&str] = &[
    "https://de1.api.radio-browser.info",
    "https://nl1.api.radio-browser.info",
    "https://at1.api.radio-browser.info",
];

pub const RADIO_GENRES: &[&str] = &[
    "Top Voted",
    "Lo-Fi",
    "Synthwave",
    "Jazz",
    "Electronic",
    "Ambient",
    "Classical",
    "Rock",
    "Hip-Hop",
    "Chillout",
];

#[derive(Debug, Deserialize)]
struct RbStation {
    stationuuid: String,
    name: String,
    url_resolved: Option<String>,
    url: Option<String>,
    homepage: Option<String>,
    favicon: Option<String>,
    country: Option<String>,
    tags: Option<String>,
    codec: Option<String>,
    bitrate: Option<u32>,
}

/// Fetch live stations from the public Radio Browser directory.
pub fn fetch_stations(query: &str, tag: Option<&str>, limit: usize) -> Result<Vec<RadioStation>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(7)))
        .build()
        .new_agent();

    let path = if !query.trim().is_empty() {
        format!(
            "/json/stations/search?name={}&order=votes&reverse=true&hidebroken=true&limit={limit}",
            url_encode(query.trim())
        )
    } else if let Some(t) = tag {
        if t.eq_ignore_ascii_case("Top Voted") || t.is_empty() {
            format!("/json/stations/topvote/{limit}?hidebroken=true")
        } else {
            format!(
                "/json/stations/bytag/{}?order=votes&reverse=true&hidebroken=true&limit={limit}",
                url_encode(&t.to_ascii_lowercase())
            )
        }
    } else {
        format!("/json/stations/topvote/{limit}?hidebroken=true")
    };

    let mut last_err = None;
    for base in RADIO_MIRRORS {
        let url = format!("{base}{path}");
        match agent
            .get(&url)
            .header("User-Agent", "Lokal-Rust/2.0 (https://github.com/lokal-music/desktop)")
            .call()
        {
            Ok(mut resp) => {
                if let Ok(items) = resp.body_mut().read_json::<Vec<RbStation>>() {
                    let stations: Vec<RadioStation> = items
                        .into_iter()
                        .filter_map(|s| {
                            let stream_url = s
                                .url_resolved
                                .filter(|u| !u.is_empty())
                                .or(s.url)
                                .filter(|u| u.starts_with("http"))?;
                            let name = s.name.trim().to_string();
                            if name.is_empty() {
                                return None;
                            }
                            Some(RadioStation {
                                id: s.stationuuid,
                                name,
                                stream_url,
                                homepage: s.homepage.filter(|h| !h.is_empty()),
                                favicon: s.favicon.filter(|f| f.starts_with("http")),
                                country: s.country.unwrap_or_default(),
                                tags: s.tags.unwrap_or_default(),
                                codec: s.codec.unwrap_or_else(|| "STREAM".into()),
                                bitrate: s.bitrate.unwrap_or(0),
                            })
                        })
                        .collect();
                    return Ok(stations);
                }
            }
            Err(e) => last_err = Some(e),
        }
    }

    Err(anyhow::anyhow!(
        "Radio Browser unreachable: {}",
        last_err.map(|e| e.to_string()).unwrap_or_default()
    ))
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
