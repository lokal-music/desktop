use crate::model::Track;
use chrono::Utc;
use serde_json::json;

/// Opt-in ListenBrainz scrobbling client. Never transmits unless user explicitly enables it
/// and provides their personal user token in Settings.
pub fn submit_listenbrainz(token: &str, track: &Track, playing_now: bool) -> bool {
    let tok = token.trim();
    if tok.is_empty() {
        return false;
    }

    let listen_type = if playing_now { "playing_now" } else { "single" };
    let mut entry = json!({
        "track_metadata": {
            "artist_name": track.artist,
            "track_name": track.title,
            "release_name": track.album,
            "additional_info": {
                "media_player": "Lokal Desktop (Rust)",
                "duration_ms": (track.duration_secs * 1000.0) as u64
            }
        }
    });
    if !playing_now {
        entry["listened_at"] = json!(Utc::now().timestamp());
    }
    let payload = json!({
        "listen_type": listen_type,
        "payload": [entry]
    });

    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(6)))
        .build()
        .new_agent();

    agent
        .post("https://api.listenbrainz.org/1/submit-listens")
        .header("Authorization", &format!("Token {tok}"))
        .header("User-Agent", "Lokal-Rust/2.0")
        .send_json(&payload)
        .is_ok()
}
