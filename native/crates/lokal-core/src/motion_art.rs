//! Motion cover resolver: batched 5-edition Spotify Canvas (Pathfinder + spclient protobuf)
//! + Apple Music editorial motion artwork URL lookup, persisted via SQLite `motion_art_cache`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

const BROWSER_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";
const SPOTIFY_SEARCH_HASH: &str =
    "bc1ca2fcd0ba1013a0fc88e6cc4f190af501851e3dafd3e1ef85840297694428";
const SPOTIFY_CANVAS_HASH: &str =
    "575138ab27cd5c1b3e54da54d0a7cc8d85485402de26340c2145f0f6bb5e7a9f";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MotionCover {
    pub url: String,
    pub source: String,
    pub is_spotify_canvas: bool,
    pub is_hls: bool,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(7)))
        .build()
        .new_agent()
}

fn norm(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_dash_suffix(s: &str) -> String {
    for sep in [" - ", " — ", " – "] {
        if let Some(pos) = s.find(sep) {
            let tail = s[pos + sep.len()..].to_ascii_lowercase();
            if tail.contains("remaster")
                || tail.contains("bonus")
                || tail.contains("edition")
                || tail.contains("deluxe")
                || tail.contains("version")
            {
                return s[..pos].trim().to_string();
            }
        }
    }
    s.trim().to_string()
}

/// Encodes up to N Spotify track URIs into one batched `spclient` Canvas protobuf request.
pub fn encode_canvas_protobuf_batch(track_uris: &[String]) -> Vec<u8> {
    fn write_varint(buf: &mut Vec<u8>, mut n: usize) {
        loop {
            let mut b = (n & 0x7F) as u8;
            n >>= 7;
            if n != 0 {
                b |= 0x80;
            }
            buf.push(b);
            if n == 0 {
                break;
            }
        }
    }
    let mut outer = Vec::with_capacity(track_uris.len() * 44);
    for uri in track_uris {
        let uri_bytes = uri.as_bytes();
        let mut inner = Vec::with_capacity(uri_bytes.len() + 4);
        inner.push(0x0A); // field 1, length-delimited
        write_varint(&mut inner, uri_bytes.len());
        inner.extend_from_slice(uri_bytes);

        outer.push(0x0A); // repeated EntityCanvasRequest
        write_varint(&mut outer, inner.len());
        outer.extend_from_slice(&inner);
    }
    outer
}

/// Scans an `spclient` protobuf response for any `canvaz.scdn.co` or `.mp4` HTTPS URL.
pub fn extract_canvas_url_from_protobuf(bytes: &[u8]) -> Option<String> {
    let haystack = String::from_utf8_lossy(bytes);
    for marker in ["https://canvaz.scdn.co/", "https://"] {
        let mut from = 0usize;
        while let Some(rel) = haystack[from..].find(marker) {
            let start = from + rel;
            let end = haystack[start..]
                .find(|c: char| !c.is_ascii_graphic() || matches!(c, '"' | '\'' | '<' | '>' | '\\'))
                .map(|r| start + r)
                .unwrap_or(haystack.len());
            let candidate = &haystack[start..end];
            if candidate.contains("canvaz") && candidate.contains(".mp4") {
                return Some(candidate.to_string());
            }
            from = start + marker.len();
        }
    }
    None
}

/// Resolves up to 5 edition-ranked Spotify track URIs via Pathfinder GraphQL `searchTracks`.
pub fn resolve_spotify_track_uris(
    title: &str,
    artist: &str,
    album: &str,
    access_token: &str,
    client_token: &str,
) -> Vec<String> {
    let target_title = norm(title);
    let target_title_nodash = norm(&strip_dash_suffix(title));
    let target_artist = norm(artist);
    let target_album = norm(album);

    let variables = json!({
        "searchTerm": format!("{} {}", strip_dash_suffix(title), artist),
        "offset": 0,
        "limit": 15,
        "numberOfTopResults": 5,
        "includeAudiobooks": false,
        "includePreReleases": false,
    });
    let extensions = json!({
        "persistedQuery": {
            "version": 1,
            "sha256Hash": SPOTIFY_SEARCH_HASH,
        }
    });
    let url = format!(
        "https://api-partner.spotify.com/pathfinder/v1/query?operationName=searchTracks&variables={}&extensions={}",
        url_encode(&variables.to_string()),
        url_encode(&extensions.to_string())
    );

    let mut req = agent()
        .get(&url)
        .header("User-Agent", BROWSER_UA)
        .header("Authorization", &format!("Bearer {access_token}"));
    if !client_token.is_empty() {
        req = req.header("client-token", client_token);
    }
    let Ok(mut resp) = req.call() else {
        return Vec::new();
    };
    let Ok(body) = resp.body_mut().read_json::<Value>() else {
        return Vec::new();
    };

    let items = body
        .pointer("/data/searchV2/tracksV2/items")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut ranked: Vec<(i32, String)> = Vec::new();
    for item in items {
        let Some(data) = item.pointer("/item/data") else {
            continue;
        };
        let Some(uri) = data.get("uri").and_then(|v| v.as_str()) else {
            continue;
        };
        if !uri.starts_with("spotify:track:") {
            continue;
        }
        let raw_name = data.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let t = norm(raw_name);
        let t_nodash = norm(&strip_dash_suffix(raw_name));
        let artists_norm: Vec<String> = data
            .pointer("/artists/items")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.pointer("/profile/name").and_then(|v| v.as_str()).map(norm))
                    .collect()
            })
            .unwrap_or_default();
        let raw_album = data
            .pointer("/albumOfTrack/name")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let al = norm(raw_album);

        let mut score = 0i32;
        if t == target_title || t_nodash == target_title || t_nodash == target_title_nodash {
            score += 6;
        } else if !target_title.is_empty() && (t.contains(&target_title) || target_title.contains(&t)) {
            score += 3;
        } else {
            continue;
        }
        if artists_norm.iter().any(|a| a == &target_artist) {
            score += 6;
        } else if artists_norm
            .iter()
            .any(|a| !target_artist.is_empty() && (a.contains(&target_artist) || target_artist.contains(a.as_str())))
        {
            score += 3;
        } else {
            continue;
        }
        if !target_album.is_empty() && !al.is_empty() {
            if al == target_album {
                score += 4;
            } else if al.contains(&target_album) || target_album.contains(&al) {
                score += 2;
            }
        }
        if !ranked.iter().any(|(_, u)| u == uri) {
            ranked.push((score, uri.to_string()));
        }
    }
    ranked.sort_by(|a, b| b.0.cmp(&a.0));
    ranked.into_iter().take(5).map(|(_, u)| u).collect()
}

/// Mints a short-lived Web Player Bearer token from a user's opt-in `sp_dc` cookie.
pub fn mint_spotify_access_token(sp_dc: &str) -> Option<String> {
    let cookie = sp_dc.trim();
    if cookie.is_empty() {
        return None;
    }
    let mut resp = agent()
        .get("https://open.spotify.com/get_access_token?reason=transport&productType=web_player")
        .header("User-Agent", BROWSER_UA)
        .header("Cookie", &format!("sp_dc={cookie}"))
        .header("App-Platform", "WebPlayer")
        .call()
        .ok()?;
    let val: Value = resp.body_mut().read_json().ok()?;
    if val.get("isAnonymous").and_then(|v| v.as_bool()) == Some(true) {
        return None;
    }
    val.get("accessToken")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// Convenience helper: mints an access token from `sp_dc` and resolves Canvas across 5 ranked editions.
pub fn fetch_spotify_canvas_for_cookie(
    title: &str,
    artist: &str,
    album: &str,
    sp_dc: &str,
) -> Option<MotionCover> {
    let token = mint_spotify_access_token(sp_dc)?;
    fetch_spotify_canvas(title, artist, album, &token, "")
}

/// Fetches a Spotify Canvas URL across up to 5 ranked editions in 1 batched protobuf call,
/// falling back to Pathfinder GraphQL `canvas` query if needed.
pub fn fetch_spotify_canvas(
    title: &str,
    artist: &str,
    album: &str,
    access_token: &str,
    client_token: &str,
) -> Option<MotionCover> {
    if access_token.trim().is_empty() {
        return None;
    }
    let uris = resolve_spotify_track_uris(title, artist, album, access_token, client_token);
    if uris.is_empty() {
        return None;
    }
    let payload = encode_canvas_protobuf_batch(&uris);
    let mut req = agent()
        .post("https://spclient.wg.spotify.com/canvaz-cache/v0/canvases")
        .header("User-Agent", BROWSER_UA)
        .header("Authorization", &format!("Bearer {access_token}"))
        .header("Content-Type", "application/x-protobuf");
    if !client_token.is_empty() {
        req = req.header("client-token", client_token);
    }
    if let Ok(mut resp) = req.send(&payload[..]) {
        if let Ok(bytes) = resp.body_mut().read_to_vec() {
            if let Some(url) = extract_canvas_url_from_protobuf(&bytes) {
                return Some(MotionCover {
                    url,
                    source: "spotify".into(),
                    is_spotify_canvas: true,
                    is_hls: false,
                });
            }
        }
    }

    // Pathfinder GraphQL canvas fallback on top candidate URI
    let first_uri = &uris[0];
    let variables = json!({ "trackUri": first_uri });
    let extensions = json!({
        "persistedQuery": {
            "version": 1,
            "sha256Hash": SPOTIFY_CANVAS_HASH,
        }
    });
    let gql_url = format!(
        "https://api-partner.spotify.com/pathfinder/v1/query?operationName=canvas&variables={}&extensions={}",
        url_encode(&variables.to_string()),
        url_encode(&extensions.to_string())
    );
    if let Ok(mut resp) = agent()
        .get(&gql_url)
        .header("User-Agent", BROWSER_UA)
        .header("Authorization", &format!("Bearer {access_token}"))
        .call()
    {
        if let Ok(body) = resp.body_mut().read_json::<Value>() {
            if let Some(url) = body
                .pointer("/data/trackUnion/canvas/url")
                .and_then(|v| v.as_str())
                .filter(|s| s.starts_with("https://"))
            {
                return Some(MotionCover {
                    url: url.to_string(),
                    source: "spotify".into(),
                    is_spotify_canvas: true,
                    is_hls: false,
                });
            }
        }
    }
    None
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batched_canvas_protobuf_encodes_and_extracts() {
        let uris = vec![
            "spotify:track:4iV5W9uYEdYUVa79Axb7Rh".to_string(),
            "spotify:track:1301WleyT98MSxVHPZCA6M".to_string(),
        ];
        let encoded = encode_canvas_protobuf_batch(&uris);
        assert!(encoded.len() > 60);
        let fake_resp = b"\x0a\x3ahttps://canvaz.scdn.co/upload/artist/abc/video/123.cnvs.mp4\x12";
        assert_eq!(
            extract_canvas_url_from_protobuf(fake_resp).as_deref(),
            Some("https://canvaz.scdn.co/upload/artist/abc/video/123.cnvs.mp4")
        );
    }
}
