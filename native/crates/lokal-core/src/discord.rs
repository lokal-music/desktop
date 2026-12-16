use crate::model::{PlaybackStatus, Track};
use chrono::Utc;
use serde_json::json;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

/// Lokal Desktop's public Discord Application ID.
pub const DEFAULT_DISCORD_CLIENT_ID: &str = "1473597925581131919";

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;

pub struct DiscordRpc {
    client_id: String,
    connected: bool,
    stream: Option<IpcStream>,
    last_attempt: Option<Instant>,
}

enum IpcStream {
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
    #[cfg(windows)]
    Pipe(std::fs::File),
}

impl IpcStream {
    fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.write_all(buf),
            #[cfg(windows)]
            Self::Pipe(f) => f.write_all(buf),
        }
    }

    fn read_exact(&mut self, buf: &mut [u8]) -> std::io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.read_exact(buf),
            #[cfg(windows)]
            Self::Pipe(f) => f.read_exact(buf),
        }
    }
}

impl DiscordRpc {
    pub fn new(client_id: Option<&str>) -> Self {
        Self {
            client_id: client_id
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(DEFAULT_DISCORD_CLIENT_ID)
                .to_string(),
            connected: false,
            stream: None,
            last_attempt: None,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn disconnect(&mut self) {
        self.stream = None;
        self.connected = false;
    }

    fn ensure_connected(&mut self) -> bool {
        if self.connected && self.stream.is_some() {
            return true;
        }
        if let Some(last) = self.last_attempt {
            if last.elapsed() < Duration::from_secs(10) {
                return false;
            }
        }
        self.last_attempt = Some(Instant::now());

        let Some(mut stream) = open_discord_ipc() else {
            return false;
        };

        let handshake = json!({
            "v": 1,
            "client_id": self.client_id
        });
        if send_frame(&mut stream, OP_HANDSHAKE, &handshake.to_string()).is_err() {
            return false;
        }
        // Drain handshake reply
        let _ = read_frame(&mut stream);
        self.stream = Some(stream);
        self.connected = true;
        true
    }

    pub fn update_activity(
        &mut self,
        track: Option<&Track>,
        station_name: Option<&str>,
        status: PlaybackStatus,
        position_secs: f64,
        hide_when_paused: bool,
    ) {
        if !self.ensure_connected() {
            return;
        }

        let pid = std::process::id();
        let nonce = format!("lokal-{}", Utc::now().timestamp_millis());

        let activity = if status == PlaybackStatus::Stopped
            || (status == PlaybackStatus::Paused && hide_when_paused)
        {
            serde_json::Value::Null
        } else if status == PlaybackStatus::Paused {
            if let Some(t) = track {
                json!({
                    "type": 2,
                    "details": truncate_discord(&t.title),
                    "state": truncate_discord(&format!("Paused · {}", t.artist)),
                    "assets": {
                        "large_image": "lokal_music",
                        "large_text": "Lokal Rust"
                    }
                })
            } else {
                serde_json::Value::Null
            }
        } else if let Some(st) = station_name {
            json!({
                "type": 2,
                "details": truncate_discord(st),
                "state": "Live Internet Radio · Lokal Rust",
                "assets": {
                    "large_image": "lokal_music",
                    "large_text": "Lokal Native Rust"
                }
            })
        } else if let Some(t) = track {
            let now_ms = Utc::now().timestamp_millis();
            let start_ms = now_ms - (position_secs.max(0.0) * 1000.0) as i64;
            let end_ms = if t.duration_secs > 1.0 {
                Some(start_ms + (t.duration_secs * 1000.0) as i64)
            } else {
                None
            };
            let mut timestamps = json!({ "start": start_ms });
            if let Some(end) = end_ms {
                timestamps["end"] = json!(end);
            }
            json!({
                "type": 2,
                "details": truncate_discord(&t.title),
                "state": truncate_discord(&format!("by {} · {}", t.artist, t.album)),
                "timestamps": timestamps,
                "assets": {
                    "large_image": "lokal_music",
                    "large_text": truncate_discord(&t.format_summary())
                }
            })
        } else {
            serde_json::Value::Null
        };

        let frame = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": pid,
                "activity": activity
            },
            "nonce": nonce
        });

        if let Some(ref mut stream) = self.stream {
            if send_frame(stream, OP_FRAME, &frame.to_string()).is_err() {
                self.disconnect();
            }
        }
    }

    pub fn clear(&mut self) {
        if self.connected {
            self.update_activity(None, None, PlaybackStatus::Stopped, 0.0, true);
        }
    }
}

fn truncate_discord(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() < 2 {
        return format!("{trimmed}\u{200b}\u{200b}");
    }
    trimmed.chars().take(126).collect()
}

fn send_frame(stream: &mut IpcStream, opcode: u32, payload: &str) -> std::io::Result<()> {
    let bytes = payload.as_bytes();
    let mut header = [0u8; 8];
    header[0..4].copy_from_slice(&opcode.to_le_bytes());
    header[4..8].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    stream.write_all(&header)?;
    stream.write_all(bytes)
}

fn read_frame(stream: &mut IpcStream) -> std::io::Result<String> {
    let mut header = [0u8; 8];
    stream.read_exact(&mut header)?;
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > 256 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "discord ipc frame too large",
        ));
    }
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body)?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

#[cfg(unix)]
fn open_discord_ipc() -> Option<IpcStream> {
    let mut dirs = Vec::new();
    for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Ok(v) = std::env::var(var) {
            if !v.is_empty() {
                dirs.push(v);
            }
        }
    }
    dirs.push("/tmp".to_string());

    for dir in dirs {
        for sub in ["", "/app/com.discordapp.Discord", "/snap.discord"] {
            for i in 0..10 {
                let path = format!("{dir}{sub}/discord-ipc-{i}");
                if let Ok(stream) = std::os::unix::net::UnixStream::connect(&path) {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(600)));
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(600)));
                    return Some(IpcStream::Unix(stream));
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn open_discord_ipc() -> Option<IpcStream> {
    for i in 0..10 {
        let pipe = format!(r"\\.\pipe\discord-ipc-{i}");
        if let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(&pipe) {
            return Some(IpcStream::Pipe(f));
        }
    }
    None
}
