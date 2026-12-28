use crate::link_v2::{
    LinkStore, PairedDeviceRecord, PairingSession, WsFrame, decode_envelope, envelope,
    run_mdns_responder, ws_handshake_response, ws_read_frame, ws_write_close, ws_write_pong,
    ws_write_text,
};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DEFAULT_REMOTE_PORT: u16 = 3421;
pub const DISCOVERY_UDP_PORT: u16 = 47832;
pub const LOKAL_LINK_PROTO: &str = "lokal-link-v2";

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteConfig {
    pub device_id: String,
    pub device_name: String,
    pub version: String,
    pub require_pin: bool,
    pub pin: String,
    #[serde(default)]
    pub db_path: Option<PathBuf>,
    #[serde(default = "default_active_user_id")]
    pub active_user_id: String,
}

fn default_active_user_id() -> String {
    "guest".to_string()
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            device_id: format!("lokal-desktop-{}", uuid::Uuid::new_v4()),
            device_name: crate::settings::default_device_name(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            require_pin: false,
            pin: crate::settings::generate_pairing_pin(),
            db_path: None,
            active_user_id: default_active_user_id(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteTrackSummary {
    pub id: String,
    pub index: usize,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: f64,
    pub quality: String,
    pub file_path: String,
    #[serde(skip_serializing)]
    pub artwork_path: Option<String>,
    pub liked: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteAlbumSummary {
    pub name: String,
    pub artist: String,
    pub year: Option<i32>,
    pub track_count: usize,
    pub first_track_id: Option<String>,
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteArtistSummary {
    pub name: String,
    pub album_count: usize,
    pub track_count: usize,
    pub first_track_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemotePlaylistSummary {
    pub id: String,
    pub name: String,
    pub track_count: usize,
    pub track_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteLyricLine {
    pub time_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteLyricsSnapshot {
    pub track_id: Option<String>,
    pub synced: bool,
    pub lines: Vec<RemoteLyricLine>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteQueueItem {
    pub queue_index: usize,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: f64,
    pub quality: String,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteQueueSnapshot {
    pub current_index: Option<usize>,
    pub items: Vec<RemoteQueueItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedDevice {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub last_seen_ms: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteOutputInfo {
    pub name: String,
    pub is_default: bool,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteUpnpInfo {
    pub id: String,
    pub name: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteStateSnapshot {
    pub playing: bool,
    pub is_live: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub quality: String,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub server_time_ms: u64,
    pub volume: f32,
    pub playback_speed: f32,
    pub shuffle: bool,
    pub repeat: String,
    pub liked: bool,
    pub eq_enabled: bool,
    pub output_device: String,
    pub artwork_rev: u64,
    #[serde(skip_serializing)]
    pub artwork_path: Option<String>,
    pub track_id: Option<String>,
    pub stream_url: Option<String>,
    pub artwork_url: Option<String>,
    pub active_lyric: Option<String>,
    pub queue_len: usize,
    pub device_name: String,
    pub connected_count: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum RemoteCommand {
    Toggle,
    Play,
    Pause,
    Next,
    Previous,
    Seek { secs: f64 },
    Volume { volume: f32 },
    ToggleShuffle,
    CycleRepeat,
    ToggleLike,
    PlayTrack { index: usize },
    PlayTrackId { track_id: String },
    QueueNext { track_id: String },
    QueueAppend { track_id: String },
    QueueJump { queue_index: usize },
    QueueRemove { queue_index: usize },
    QueueMove { from: usize, to: usize },
    QueueClear,
    SetSpeed { speed: f32 },
    SetEqEnabled { enabled: bool },
    SetShuffle { enabled: bool },
    SetRepeat { mode: String },
    SetTrackLike { track_id: String, liked: bool },
    FadePause,
    SelectOutput { name: String },
    CastUpnp { device_id: String },
    HandoffPull,
    HandoffPush {
        track_id: Option<String>,
        title: Option<String>,
        artist: Option<String>,
        #[serde(default)]
        position_ms: u64,
        #[serde(default = "default_true_val")]
        play: bool,
    },
}

fn default_true_val() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct RegisterDeviceBody {
    device_id: String,
    name: String,
    #[serde(default = "default_platform")]
    platform: String,
}

fn default_platform() -> String {
    "web".to_string()
}

#[derive(Debug, Deserialize)]
struct HandoffPushBody {
    track_id: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    #[serde(default)]
    position_ms: u64,
    #[serde(default = "default_true_val")]
    play: bool,
}

struct SharedRemoteData {
    config: RemoteConfig,
    base_url: String,
    lan_ip: String,
    port: u16,
    state: RemoteStateSnapshot,
    tracks: Vec<RemoteTrackSummary>,
    albums: Vec<RemoteAlbumSummary>,
    artists: Vec<RemoteArtistSummary>,
    playlists: Vec<RemotePlaylistSummary>,
    queue: RemoteQueueSnapshot,
    lyrics: RemoteLyricsSnapshot,
    audio_outputs: Vec<RemoteOutputInfo>,
    upnp_renderers: Vec<RemoteUpnpInfo>,
    connected_devices: HashMap<String, ConnectedDevice>,
    ws_connected: HashMap<String, Arc<AtomicBool>>,
    link_store: LinkStore,
    artwork_rev: u64,
    last_track_id: Option<String>,
}

impl SharedRemoteData {
    fn new(config: RemoteConfig, lan_ip: String, port: u16, link_store: LinkStore) -> Self {
        let base_url = format!("http://{lan_ip}:{port}");
        let mut state = RemoteStateSnapshot::default();
        state.device_name = config.device_name.clone();
        state.playback_speed = 1.0;
        Self {
            config,
            base_url,
            lan_ip,
            port,
            state,
            tracks: Vec::new(),
            albums: Vec::new(),
            artists: Vec::new(),
            playlists: Vec::new(),
            queue: RemoteQueueSnapshot::default(),
            lyrics: RemoteLyricsSnapshot::default(),
            audio_outputs: Vec::new(),
            upnp_renderers: Vec::new(),
            connected_devices: HashMap::new(),
            ws_connected: HashMap::new(),
            link_store,
            artwork_rev: 1,
            last_track_id: None,
        }
    }

    fn electron_remote_state(&self) -> serde_json::Value {
        let st = &self.state;
        let current_track = st.track_id.as_ref().map(|tid| {
            let extra = self.tracks.iter().find(|t| &t.id == tid);
            let file_type = extra
                .and_then(|t| Path::new(&t.file_path).extension().and_then(|e| e.to_str()))
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_else(|| "bin".to_string());
            serde_json::json!({
                "id": tid,
                "title": st.title,
                "artist": st.artist,
                "album": st.album,
                "duration": st.duration_secs,
                "fileType": file_type,
                "hasArtwork": st.artwork_path.is_some(),
                "liked": st.liked,
            })
        });
        let queue_json: Vec<serde_json::Value> = self
            .queue
            .items
            .iter()
            .map(|q| {
                let extra = self.tracks.iter().find(|t| t.id == q.track_id);
                let file_type = extra
                    .and_then(|t| Path::new(&t.file_path).extension().and_then(|e| e.to_str()))
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_else(|| "bin".to_string());
                serde_json::json!({
                    "id": q.track_id,
                    "title": q.title,
                    "artist": q.artist,
                    "album": q.album,
                    "duration": q.duration_secs,
                    "fileType": file_type,
                    "hasArtwork": extra.and_then(|t| t.artwork_path.as_ref()).is_some(),
                    "liked": extra.map(|t| t.liked).unwrap_or(false),
                })
            })
            .collect();
        let repeat = match st.repeat.as_str() {
            "all" | "one" => st.repeat.as_str(),
            _ => "none",
        };
        let current_index = self.queue.current_index.map(|i| i as i64).unwrap_or(-1);
        serde_json::json!({
            "connected": true,
            "isPlaying": st.playing,
            "progress": st.position_secs.max(0.0),
            "duration": st.duration_secs.max(0.0),
            "volume": st.volume.clamp(0.0, 1.0),
            "repeat": repeat,
            "shuffle": st.shuffle,
            "currentTrack": current_track,
            "updatedAt": now_ms(),
            "queue": queue_json,
            "currentIndex": current_index,
            "userId": self.config.active_user_id,
        })
    }

    fn prune_stale_devices(&mut self) {
        let now = now_ms();
        self.connected_devices
            .retain(|_, d| now.saturating_sub(d.last_seen_ms) <= 60_000);
    }

    fn enriched_state(&self) -> RemoteStateSnapshot {
        let mut st = self.state.clone();
        st.server_time_ms = now_ms();
        st.device_name = self.config.device_name.clone();
        st.artwork_rev = self.artwork_rev;
        let now = st.server_time_ms;
        st.connected_count = self
            .connected_devices
            .values()
            .filter(|d| now.saturating_sub(d.last_seen_ms) <= 60_000)
            .count();
        if let Some(ref tid) = st.track_id {
            if !st.is_live {
                st.stream_url = Some(format!("{}/api/stream/{}", self.base_url, tid));
                st.artwork_url = Some(format!(
                    "{}/api/artwork/{}?v={}",
                    self.base_url, tid, self.artwork_rev
                ));
            } else {
                st.stream_url = None;
                st.artwork_url = None;
            }
        } else {
            st.stream_url = None;
            st.artwork_url = None;
        }
        st
    }
}

/// Embedded pure-Rust Lokal Link v2 Server:
/// - UDP LAN Discovery Beacon (UDP :47832)
/// - Real-Time SSE state push (`GET /api/events`)
/// - Optional 6-digit Pairing PIN (`X-Lokal-Pin` / `?pin=`)
/// - Full Morneye-style Multi-Device Remote, Queue, Lyrics, Outputs, UPnP & Seamless Handoff
pub struct RemoteServer {
    port: u16,
    lan_ip: String,
    stop: Arc<AtomicBool>,
    state_rev: Arc<AtomicU64>,
    shared: Arc<RwLock<SharedRemoteData>>,
    cmd_rx: Receiver<RemoteCommand>,
    http_handle: Option<JoinHandle<()>>,
    beacon_handle: Option<JoinHandle<()>>,
    mdns_handle: Option<JoinHandle<()>>,
}

impl RemoteServer {
    pub fn start(port: u16) -> std::io::Result<Self> {
        Self::start_with_config(port, RemoteConfig::default())
    }

    pub fn start_with_config(port: u16, mut config: RemoteConfig) -> std::io::Result<Self> {
        let link_store = match config.db_path.as_deref() {
            Some(p) => LinkStore::open(p).unwrap_or_else(|_| {
                LinkStore::open_in_memory().expect("in-memory link store")
            }),
            None => LinkStore::open_in_memory().expect("in-memory link store"),
        };
        config.device_id = link_store.desktop_id();

        let listener = TcpListener::bind(("0.0.0.0", port))?;
        let actual_port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;

        let lan_ip = detect_lan_ip().unwrap_or_else(|| "127.0.0.1".to_string());
        let stop = Arc::new(AtomicBool::new(false));
        let state_rev = Arc::new(AtomicU64::new(1));
        let mdns_id = config.device_id.clone();
        let mdns_name = config.device_name.clone();
        let mdns_ver = config.version.clone();
        let shared = Arc::new(RwLock::new(SharedRemoteData::new(
            config,
            lan_ip.clone(),
            actual_port,
            link_store,
        )));
        let (cmd_tx, cmd_rx) = mpsc::channel();

        let stop_http = Arc::clone(&stop);
        let shared_http = Arc::clone(&shared);
        let rev_http = Arc::clone(&state_rev);

        let http_handle = thread::Builder::new()
            .name("lokal-link-http".into())
            .spawn(move || {
                while !stop_http.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, peer)) => {
                            let peer_ip = peer.ip().to_string();
                            let st = Arc::clone(&shared_http);
                            let tx = cmd_tx.clone();
                            let stop_conn = Arc::clone(&stop_http);
                            let rev_conn = Arc::clone(&rev_http);
                            thread::spawn(move || {
                                let _ = handle_connection(stream, peer_ip, st, tx, stop_conn, rev_conn);
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(25));
                        }
                        Err(_) => break,
                    }
                }
            })?;

        let stop_beacon = Arc::clone(&stop);
        let shared_beacon = Arc::clone(&shared);
        let beacon_handle = thread::Builder::new()
            .name("lokal-link-beacon".into())
            .spawn(move || {
                run_udp_discovery_beacon(stop_beacon, shared_beacon);
            })
            .ok();

        let stop_mdns = Arc::clone(&stop);
        let mdns_ip = lan_ip.clone();
        let mdns_handle = thread::Builder::new()
            .name("lokal-link-mdns".into())
            .spawn(move || {
                run_mdns_responder(stop_mdns, mdns_id, mdns_name, mdns_ver, mdns_ip, actual_port);
            })
            .ok();

        Ok(Self {
            port: actual_port,
            lan_ip,
            stop,
            state_rev,
            shared,
            cmd_rx,
            http_handle: Some(http_handle),
            beacon_handle,
            mdns_handle,
        })
    }

    pub fn desktop_id(&self) -> String {
        self.shared.read().link_store.desktop_id()
    }

    pub fn create_pairing(&self) -> PairingSession {
        let guard = self.shared.read();
        guard
            .link_store
            .create_pairing(&guard.config.active_user_id, &guard.lan_ip, guard.port)
    }

    pub fn active_pairing(&self) -> Option<PairingSession> {
        self.shared.read().link_store.active_pairing()
    }

    pub fn paired_devices(&self) -> Vec<PairedDeviceRecord> {
        let guard = self.shared.read();
        let mut list = guard.link_store.list_devices(&guard.config.active_user_id);
        for d in &mut list {
            d.connected = guard.ws_connected.contains_key(&d.id);
        }
        list
    }

    pub fn revoke_paired_device(&self, device_id: &str) -> bool {
        let mut guard = self.shared.write();
        let ok = guard
            .link_store
            .revoke_device(device_id, &guard.config.active_user_id);
        if let Some(flag) = guard.ws_connected.remove(device_id) {
            flag.store(true, Ordering::Release);
        }
        ok
    }

    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.lan_ip, self.port)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn update_config(&self, config: RemoteConfig) {
        let mut guard = self.shared.write();
        guard.config = config;
        guard.state.device_name = guard.config.device_name.clone();
        self.state_rev.fetch_add(1, Ordering::Release);
    }

    pub fn update_state(&self, mut state: RemoteStateSnapshot) {
        let mut guard = self.shared.write();
        let prev = &guard.state;
        let track_changed = prev.track_id != state.track_id;
        let significant = track_changed
            || prev.playing != state.playing
            || prev.is_live != state.is_live
            || prev.title != state.title
            || prev.artist != state.artist
            || prev.shuffle != state.shuffle
            || prev.repeat != state.repeat
            || prev.liked != state.liked
            || prev.eq_enabled != state.eq_enabled
            || prev.output_device != state.output_device
            || prev.active_lyric != state.active_lyric
            || prev.queue_len != state.queue_len
            || (prev.volume - state.volume).abs() > 0.005
            || (prev.playback_speed - state.playback_speed).abs() > 0.005
            || (prev.position_secs - state.position_secs).abs() > 0.85;

        if track_changed {
            guard.artwork_rev = guard.artwork_rev.wrapping_add(1);
            guard.last_track_id = state.track_id.clone();
        }
        state.artwork_rev = guard.artwork_rev;
        if state.playback_speed <= 0.01 {
            state.playback_speed = 1.0;
        }
        guard.state = state;
        if significant {
            self.state_rev.fetch_add(1, Ordering::Release);
        }
    }

    pub fn update_library(&self, tracks: Vec<RemoteTrackSummary>) {
        self.shared.write().tracks = tracks;
    }

    pub fn update_collections(
        &self,
        albums: Vec<RemoteAlbumSummary>,
        artists: Vec<RemoteArtistSummary>,
        playlists: Vec<RemotePlaylistSummary>,
    ) {
        let mut guard = self.shared.write();
        guard.albums = albums;
        guard.artists = artists;
        guard.playlists = playlists;
    }

    pub fn update_queue(&self, queue: RemoteQueueSnapshot) {
        let mut guard = self.shared.write();
        let changed = guard.queue.current_index != queue.current_index
            || guard.queue.items.len() != queue.items.len()
            || guard
                .queue
                .items
                .first()
                .map(|i| i.track_id.as_str())
                != queue.items.first().map(|i| i.track_id.as_str());
        guard.queue = queue;
        if changed {
            self.state_rev.fetch_add(1, Ordering::Release);
        }
    }

    pub fn update_lyrics(&self, lyrics: RemoteLyricsSnapshot) {
        let mut guard = self.shared.write();
        let changed = guard.lyrics.track_id != lyrics.track_id
            || guard.lyrics.lines.len() != lyrics.lines.len();
        guard.lyrics = lyrics;
        if changed {
            self.state_rev.fetch_add(1, Ordering::Release);
        }
    }

    pub fn update_devices_state(
        &self,
        audio_outputs: Vec<RemoteOutputInfo>,
        upnp_renderers: Vec<RemoteUpnpInfo>,
    ) {
        let mut guard = self.shared.write();
        guard.audio_outputs = audio_outputs;
        guard.upnp_renderers = upnp_renderers;
    }

    pub fn connected_devices(&self) -> Vec<ConnectedDevice> {
        let mut guard = self.shared.write();
        guard.prune_stale_devices();
        let mut list: Vec<ConnectedDevice> = guard.connected_devices.values().cloned().collect();
        list.sort_by(|a, b| b.last_seen_ms.cmp(&a.last_seen_ms));
        list
    }

    pub fn poll_commands(&self) -> Vec<RemoteCommand> {
        let mut out = Vec::new();
        while let Ok(c) = self.cmd_rx.try_recv() {
            out.push(c);
        }
        out
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        {
            let mut guard = self.shared.write();
            for (_, flag) in guard.ws_connected.drain() {
                flag.store(true, Ordering::Release);
            }
        }
        if let Some(h) = self.http_handle.take() {
            let _ = h.join();
        }
        if let Some(h) = self.beacon_handle.take() {
            let _ = h.join();
        }
        if let Some(h) = self.mdns_handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for RemoteServer {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn detect_lan_ip() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let addr = sock.local_addr().ok()?;
    Some(addr.ip().to_string())
}

fn run_udp_discovery_beacon(stop: Arc<AtomicBool>, shared: Arc<RwLock<SharedRemoteData>>) {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return;
    };
    let _ = sock.set_broadcast(true);
    let target = format!("255.255.255.255:{DISCOVERY_UDP_PORT}");

    while !stop.load(Ordering::Acquire) {
        let payload = {
            let guard = shared.read();
            let st = &guard.state;
            serde_json::json!({
                "proto": LOKAL_LINK_PROTO,
                "id": guard.config.device_id,
                "name": guard.config.device_name,
                "platform": "desktop",
                "version": guard.config.version,
                "host": guard.lan_ip,
                "port": guard.port,
                "playing": st.playing,
                "title": st.title,
                "artist": st.artist,
                "position_ms": (st.position_secs.max(0.0) * 1000.0) as u64,
                "duration_ms": (st.duration_secs.max(0.0) * 1000.0) as u64,
                "pin_required": guard.config.require_pin,
            })
        };
        if let Ok(bytes) = serde_json::to_vec(&payload) {
            let _ = sock.send_to(&bytes, &target);
        }
        // Sleep 2s in 100ms chunks so shutdown is instantaneous
        for _ in 0..20 {
            if stop.load(Ordering::Acquire) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

fn translate_electron_command(action: &str, value: &serde_json::Value) -> Option<RemoteCommand> {
    match action {
        "togglePlay" => Some(RemoteCommand::Toggle),
        "play" => Some(RemoteCommand::Play),
        "pause" => Some(RemoteCommand::Pause),
        "fadePause" => Some(RemoteCommand::FadePause),
        "next" => Some(RemoteCommand::Next),
        "prev" => Some(RemoteCommand::Previous),
        "volume" => value.as_f64().map(|v| RemoteCommand::Volume {
            volume: (v as f32).clamp(0.0, 2.0),
        }),
        "seek" => value.as_f64().map(|secs| RemoteCommand::Seek {
            secs: secs.max(0.0),
        }),
        "toggleLike" => Some(RemoteCommand::ToggleLike),
        "setTrackLike" => {
            let track_id = value.get("trackId")?.as_str()?.to_string();
            let liked = value.get("liked")?.as_bool()?;
            Some(RemoteCommand::SetTrackLike { track_id, liked })
        }
        "setShuffle" => value
            .as_bool()
            .map(|enabled| RemoteCommand::SetShuffle { enabled }),
        "setRepeat" => {
            let mode = value.as_str()?;
            if matches!(mode, "none" | "one" | "all") {
                Some(RemoteCommand::SetRepeat {
                    mode: mode.to_string(),
                })
            } else {
                None
            }
        }
        "playLibraryTrack" => {
            let tid = value
                .get("trackId")
                .or_else(|| value.get("id"))
                .and_then(|v| v.as_str())?;
            Some(RemoteCommand::PlayTrackId {
                track_id: tid.to_string(),
            })
        }
        "playNextTracks" => {
            let tid = value
                .get("trackIds")
                .and_then(|a| a.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .or_else(|| {
                    value
                        .get("tracks")
                        .and_then(|a| a.as_array())
                        .and_then(|a| a.first())
                        .and_then(|t| t.get("id"))
                        .and_then(|v| v.as_str())
                })?;
            Some(RemoteCommand::QueueNext {
                track_id: tid.to_string(),
            })
        }
        "queueTracks" => {
            let tid = value
                .get("trackIds")
                .and_then(|a| a.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .or_else(|| {
                    value
                        .get("tracks")
                        .and_then(|a| a.as_array())
                        .and_then(|a| a.first())
                        .and_then(|t| t.get("id"))
                        .and_then(|v| v.as_str())
                })?;
            Some(RemoteCommand::QueueAppend {
                track_id: tid.to_string(),
            })
        }
        "playQueueIndex" => value
            .as_u64()
            .map(|idx| RemoteCommand::QueueJump { queue_index: idx as usize }),
        "removeFromQueue" => value
            .get("index")
            .and_then(|v| v.as_u64())
            .map(|idx| RemoteCommand::QueueRemove { queue_index: idx as usize }),
        "reorderQueue" => {
            let from = value.get("from")?.as_u64()? as usize;
            let to = value.get("to")?.as_u64()? as usize;
            Some(RemoteCommand::QueueMove { from, to })
        }
        "clearQueue" => Some(RemoteCommand::QueueClear),
        "handoff" => Some(RemoteCommand::HandoffPush {
            track_id: value
                .get("trackId")
                .or_else(|| value.get("track_id"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            title: value.get("title").and_then(|v| v.as_str()).map(|s| s.to_string()),
            artist: value.get("artist").and_then(|v| v.as_str()).map(|s| s.to_string()),
            position_ms: value
                .get("positionMs")
                .or_else(|| value.get("position_ms"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            play: value.get("play").and_then(|v| v.as_bool()).unwrap_or(true),
        }),
        _ => None,
    }
}

fn serve_ws_link(
    mut stream: TcpStream,
    ws_key: &str,
    device: crate::link_v2::PairedDevice,
    shared: Arc<RwLock<SharedRemoteData>>,
    tx: Sender<RemoteCommand>,
    stop: Arc<AtomicBool>,
    state_rev: Arc<AtomicU64>,
) -> std::io::Result<()> {
    let handshake = ws_handshake_response(ws_key);
    stream.write_all(handshake.as_bytes())?;
    stream.flush()?;

    let kill_flag = Arc::new(AtomicBool::new(false));
    let (desktop_id, desktop_name, user_id, hist_n, ops_n, initial_state) = {
        let mut guard = shared.write();
        if let Some(prev) = guard.ws_connected.insert(device.id.clone(), Arc::clone(&kill_flag)) {
            prev.store(true, Ordering::Release);
        }
        let (hn, on) = guard.link_store.sync_counts(&device.user_id);
        (
            guard.link_store.desktop_id(),
            guard.config.device_name.clone(),
            device.user_id.clone(),
            hn,
            on,
            guard.electron_remote_state(),
        )
    };

    let hello_msg = envelope(
        "hello",
        serde_json::json!({
            "desktopId": desktop_id,
            "name": desktop_name,
            "platform": "win32",
            "user": { "id": user_id },
            "proto": 1,
            "capabilities": ["remote", "handoff", "history", "library", "theme", "track_lifecycle"],
            "syncPreview": { "history": hist_n, "operations": ops_n },
        }),
        None,
    );
    ws_write_text(&mut stream, &hello_msg)?;
    let state_msg = envelope("state", initial_state, None);
    ws_write_text(&mut stream, &state_msg)?;

    let _ = stream.set_read_timeout(Some(Duration::from_millis(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut last_rev = state_rev.load(Ordering::Acquire);
    let mut last_ping = std::time::Instant::now();
    let mut reader = BufReader::new(stream.try_clone()?);

    while !stop.load(Ordering::Acquire) && !kill_flag.load(Ordering::Acquire) {
        let cur_rev = state_rev.load(Ordering::Acquire);
        if cur_rev != last_rev {
            let snap = shared.read().electron_remote_state();
            if ws_write_text(&mut stream, &envelope("state", snap, None)).is_err() {
                break;
            }
            last_rev = cur_rev;
        }
        match ws_read_frame(&mut reader) {
            Ok(Some(WsFrame::Text(raw))) => {
                let Ok(env) = decode_envelope(&raw) else {
                    let _ = ws_write_text(
                        &mut stream,
                        &envelope("ack", serde_json::json!({"ok": false, "error": "Invalid link message"}), None),
                    );
                    continue;
                };
                let store = shared.read().link_store.clone();
                store.touch_device(&device.id);
                match env.msg_type.as_str() {
                    "hello" => {
                        if let Some(dname) = env.body.get("deviceName").and_then(|v| v.as_str()) {
                            store.update_device_name(&device.id, &device.user_id, dname);
                        }
                    }
                    "command" => {
                        let action = env.body.get("action").and_then(|v| v.as_str()).unwrap_or("");
                        let val = env.body.get("value").unwrap_or(&serde_json::Value::Null);
                        if let Some(cmd) = translate_electron_command(action, val) {
                            let _ = tx.send(cmd);
                            let _ = ws_write_text(
                                &mut stream,
                                &envelope("ack", serde_json::json!({"ok": true}), Some(&env.id)),
                            );
                        } else {
                            let _ = ws_write_text(
                                &mut stream,
                                &envelope("ack", serde_json::json!({"ok": false, "error": "Unsupported command"}), Some(&env.id)),
                            );
                        }
                    }
                    "queue" => {
                        let (q, idx) = {
                            let guard = shared.read();
                            let snap = guard.electron_remote_state();
                            (
                                snap.get("queue").cloned().unwrap_or(serde_json::json!([])),
                                snap.get("currentIndex").cloned().unwrap_or(serde_json::json!(-1)),
                            )
                        };
                        let _ = ws_write_text(
                            &mut stream,
                            &envelope("queue", serde_json::json!({"queue": q, "index": idx}), Some(&env.id)),
                        );
                    }
                    "history.pull" => {
                        let cursor = env.body.get("cursor").and_then(|v| v.as_i64()).unwrap_or(0);
                        let res = store.pull_history(&device.user_id, cursor);
                        let _ = ws_write_text(&mut stream, &envelope("history.events", res, Some(&env.id)));
                    }
                    "history.push" => {
                        let items = env.body.get("items").and_then(|v| v.as_array()).map(|v| v.as_slice()).unwrap_or(&[]);
                        let accepted = store.push_history(items, &device.user_id, &device.id);
                        let _ = ws_write_text(
                            &mut stream,
                            &envelope("ack", serde_json::json!({"ok": true, "accepted": accepted}), Some(&env.id)),
                        );
                    }
                    "library.pull" => {
                        let cursor = env.body.get("cursor").and_then(|v| v.as_i64()).unwrap_or(0);
                        let lifecycle = env.body.get("trackLifecycle").and_then(|v| v.as_bool()).unwrap_or(true);
                        let res = store.pull_library_ops(&device.user_id, cursor, lifecycle);
                        let _ = ws_write_text(&mut stream, &envelope("library.ops", res, Some(&env.id)));
                    }
                    "library.push" => {
                        let items = env.body.get("items").and_then(|v| v.as_array()).map(|v| v.as_slice()).unwrap_or(&[]);
                        let accepted = store.push_library_ops(items, &device.user_id, &device.id);
                        let _ = ws_write_text(
                            &mut stream,
                            &envelope("ack", serde_json::json!({"ok": true, "accepted": accepted}), Some(&env.id)),
                        );
                    }
                    "bye" => {
                        let _ = ws_write_close(&mut stream, 1000, "bye");
                        break;
                    }
                    _ => {}
                }
            }
            Ok(Some(WsFrame::Ping(p))) => {
                if ws_write_pong(&mut stream, &p).is_err() {
                    break;
                }
            }
            Ok(Some(WsFrame::Pong)) | Ok(None) => {}
            Ok(Some(WsFrame::Close)) | Err(_) => break,
        }
        if last_ping.elapsed() >= Duration::from_secs(25) {
            last_ping = std::time::Instant::now();
        }
    }

    let mut guard = shared.write();
    if guard.ws_connected.get(&device.id).is_some_and(|f| Arc::ptr_eq(f, &kill_flag)) {
        guard.ws_connected.remove(&device.id);
    }
    Ok(())
}

fn handle_connection(
    mut stream: TcpStream,
    peer_ip: String,
    shared: Arc<RwLock<SharedRemoteData>>,
    tx: Sender<RemoteCommand>,
    stop: Arc<AtomicBool>,
    state_rev: Arc<AtomicU64>,
) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line)? == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(());
    }
    let method = parts[0];
    let raw_path = parts[1];

    let mut content_len = 0usize;
    let mut range_header: Option<String> = None;
    let mut pin_header: Option<String> = None;
    let mut remote_token_header: Option<String> = None;
    let mut ws_upgrade = false;
    let mut ws_key: Option<String> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if let Some((k, v)) = trimmed.split_once(':') {
            let k_lower = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match k_lower.as_str() {
                "content-length" => {
                    content_len = val.parse().unwrap_or(0).min(256 * 1024);
                }
                "range" => {
                    range_header = Some(val.to_string());
                }
                "x-lokal-pin" => {
                    pin_header = Some(val.to_string());
                }
                "x-remote-token" => {
                    remote_token_header = Some(val.to_string());
                }
                "upgrade" if val.eq_ignore_ascii_case("websocket") => {
                    ws_upgrade = true;
                }
                "sec-websocket-key" => {
                    ws_key = Some(val.to_string());
                }
                _ => {}
            }
        }
    }

    let (path, query) = raw_path.split_once('?').unwrap_or((raw_path, ""));

    if method == "OPTIONS" {
        let hdr = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET,POST,OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type,X-Lokal-Pin,X-Remote-Token\r\nConnection: close\r\n\r\n";
        return stream.write_all(hdr.as_bytes());
    }

    // Authenticate paired mobile token if provided via header or query
    let candidate_token = remote_token_header
        .clone()
        .or_else(|| query_param(query, "token"));
    let paired_device = candidate_token
        .as_deref()
        .and_then(|tok| shared.read().link_store.authenticate(tok));

    // WebSocket upgrade for Lokal Link v2 (`GET /api/remote/ws`)
    if method == "GET" && path == "/api/remote/ws" && ws_upgrade {
        let Some(ref key) = ws_key else {
            return write_response(&mut stream, "400 Bad Request", "text/plain", b"Missing WebSocket key");
        };
        let Some(dev) = paired_device else {
            return write_response(&mut stream, "401 Unauthorized", "application/json", br#"{"error":"Unauthorized"}"#);
        };
        let active_uid = shared.read().config.active_user_id.clone();
        if dev.user_id != active_uid {
            return write_response(&mut stream, "401 Unauthorized", "application/json", br#"{"error":"Profile mismatch"}"#);
        }
        return serve_ws_link(stream, key, dev, shared, tx, stop, state_rev);
    }

    // Public routes (PWA + info discovery + pairing + zero-secret identity challenge)
    match (method, path) {
        ("GET", "/") | ("GET", "/remote") => {
            return write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                REMOTE_HTML.as_bytes(),
            );
        }
        ("GET", "/api/info") => {
            let guard = shared.read();
            let info = serde_json::json!({
                "proto": LOKAL_LINK_PROTO,
                "id": guard.config.device_id,
                "name": guard.config.device_name,
                "platform": "win32",
                "version": guard.config.version,
                "pin_required": guard.config.require_pin,
                "base_url": guard.base_url,
                "capabilities": ["playback", "queue", "lyrics", "handoff", "stream", "eq", "devices", "remote", "history", "library"],
            });
            let body = serde_json::to_vec(&info).unwrap_or_default();
            return write_response(&mut stream, "200 OK", "application/json", &body);
        }
        ("POST", "/api/remote/pair") => {
            let mut body = vec![0u8; content_len];
            if content_len > 0 {
                reader.read_exact(&mut body)?;
            }
            let Ok(req) = serde_json::from_slice::<serde_json::Value>(&body) else {
                return write_response(&mut stream, "400 Bad Request", "application/json", br#"{"error":"Invalid JSON"}"#);
            };
            let code = req.get("code").and_then(|v| v.as_str()).unwrap_or("");
            let dev_id = req.get("deviceId").and_then(|v| v.as_str()).unwrap_or("");
            let dev_name = req.get("deviceName").and_then(|v| v.as_str()).unwrap_or("");
            let (store, desk_name) = {
                let g = shared.read();
                (g.link_store.clone(), g.config.device_name.clone())
            };
            match store.pair(code, dev_id, dev_name, &peer_ip, &desk_name) {
                Ok(res) => {
                    let bytes = serde_json::to_vec(&res).unwrap_or_default();
                    return write_response(&mut stream, "200 OK", "application/json", &bytes);
                }
                Err((status, msg)) => {
                    let st_str = match status {
                        400 => "400 Bad Request",
                        401 => "401 Unauthorized",
                        429 => "429 Too Many Requests",
                        _ => "500 Internal Server Error",
                    };
                    let bytes = serde_json::json!({ "error": msg }).to_string();
                    return write_response(&mut stream, st_str, "application/json", bytes.as_bytes());
                }
            }
        }
        ("POST", "/api/remote/identity") => {
            let mut body = vec![0u8; content_len];
            if content_len > 0 {
                reader.read_exact(&mut body)?;
            }
            let Ok(req) = serde_json::from_slice::<serde_json::Value>(&body) else {
                return write_response(&mut stream, "400 Bad Request", "application/json", br#"{"error":"Invalid JSON"}"#);
            };
            let dev_id = req.get("deviceId").and_then(|v| v.as_str()).unwrap_or("");
            let challenge = req.get("challenge").and_then(|v| v.as_str()).unwrap_or("");
            let (store, uid) = {
                let g = shared.read();
                (g.link_store.clone(), g.config.active_user_id.clone())
            };
            match store.identity(dev_id, challenge, &uid) {
                Ok(proof) => {
                    let bytes = serde_json::to_vec(&proof).unwrap_or_default();
                    return write_response(&mut stream, "200 OK", "application/json", &bytes);
                }
                Err((status, msg)) => {
                    let st_str = match status {
                        400 => "400 Bad Request",
                        401 => "401 Unauthorized",
                        _ => "500 Internal Server Error",
                    };
                    let bytes = serde_json::json!({ "error": msg }).to_string();
                    return write_response(&mut stream, st_str, "application/json", bytes.as_bytes());
                }
            }
        }
        _ => {}
    }

    // Electron/Mobile `/api/remote/*` endpoints
    if path.starts_with("/api/remote/") {
        let require_pin = shared.read().config.require_pin;
        if paired_device.is_none() && require_pin {
            return write_response(&mut stream, "401 Unauthorized", "application/json", br#"{"error":"Unauthorized"}"#);
        }
        let active_uid = shared.read().config.active_user_id.clone();
        let is_paired_user = paired_device
            .as_ref()
            .is_some_and(|d| d.user_id == active_uid);

        match (method, path) {
            ("GET", "/api/remote/state") => {
                let bytes = serde_json::to_vec(&shared.read().electron_remote_state()).unwrap_or_default();
                return write_response(&mut stream, "200 OK", "application/json", &bytes);
            }
            ("POST", "/api/remote/command") => {
                let mut body = vec![0u8; content_len];
                if content_len > 0 {
                    reader.read_exact(&mut body)?;
                }
                let Ok(req) = serde_json::from_slice::<serde_json::Value>(&body) else {
                    return write_response(&mut stream, "400 Bad Request", "application/json", br#"{"error":"Invalid JSON"}"#);
                };
                let action = req.get("action").and_then(|v| v.as_str()).unwrap_or("");
                let value = req.get("value").unwrap_or(&serde_json::Value::Null);
                if let Some(cmd) = translate_electron_command(action, value) {
                    let _ = tx.send(cmd);
                    return write_response(&mut stream, "200 OK", "application/json", br#"{"ok":true}"#);
                }
                return write_response(&mut stream, "400 Bad Request", "application/json", br#"{"error":"Unsupported remote command"}"#);
            }
            ("GET", "/api/remote/connection") => {
                let g = shared.read();
                let url = format!("{}/remote", g.base_url);
                let payload = serde_json::json!({
                    "sameWifiRequired": true,
                    "primary": url,
                    "urls": [url],
                    "tokenRequired": g.config.require_pin,
                });
                let bytes = serde_json::to_vec(&payload).unwrap_or_default();
                return write_response(&mut stream, "200 OK", "application/json", &bytes);
            }
            ("GET", "/api/remote/profile") => {
                if !is_paired_user {
                    return write_response(&mut stream, "403 Forbidden", "application/json", br#"{"error":"Pair this phone first."}"#);
                }
                let store = shared.read().link_store.clone();
                let prof = store.load_user_profile(&active_uid);
                let payload = serde_json::json!({
                    "profile": prof.map(|u| serde_json::json!({
                        "id": u.id,
                        "username": u.username,
                        "displayName": u.display_name,
                        "hasAvatar": u.avatar_path.as_ref().is_some_and(|p| Path::new(p).is_file()),
                    }))
                });
                let bytes = serde_json::to_vec(&payload).unwrap_or_default();
                return write_response(&mut stream, "200 OK", "application/json", &bytes);
            }
            ("GET", "/api/remote/profile/avatar") => {
                if !is_paired_user {
                    return write_response(&mut stream, "403 Forbidden", "application/json", br#"{"error":"Pair this phone first."}"#);
                }
                let store = shared.read().link_store.clone();
                let avatar = store.load_user_profile(&active_uid).and_then(|u| u.avatar_path);
                return serve_artwork_path(&mut stream, avatar.as_deref());
            }
            ("GET", "/api/remote/files") => {
                if !is_paired_user {
                    return write_response(&mut stream, "403 Forbidden", "application/json", br#"{"error":"Pair this phone first."}"#);
                }
                return write_response(
                    &mut stream,
                    "200 OK",
                    "application/json",
                    br#"{"originalFiles":true,"contentMatching":false,"sizeMatching":false}"#,
                );
            }
            ("GET", p) if p.starts_with("/api/remote/files/") => {
                if !is_paired_user {
                    return write_response(&mut stream, "403 Forbidden", "application/json", br#"{"error":"Pair this phone first."}"#);
                }
                let tid = url_decode(p.trim_start_matches("/api/remote/files/"));
                let file_path = shared
                    .read()
                    .tracks
                    .iter()
                    .find(|t| t.id == tid)
                    .map(|t| t.file_path.clone());
                if let Some(fp) = file_path {
                    return serve_audio_file(&mut stream, Path::new(&fp), None);
                }
                return write_response(&mut stream, "404 Not Found", "text/plain", b"Track not found");
            }
            ("POST", "/api/remote/library/lyrics") => {
                if !is_paired_user {
                    return write_response(&mut stream, "403 Forbidden", "application/json", br#"{"error":"Pair this phone first."}"#);
                }
                let mut body = vec![0u8; content_len];
                if content_len > 0 {
                    reader.read_exact(&mut body)?;
                }
                let ids: Vec<String> = serde_json::from_slice::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v.get("ids").and_then(|a| a.as_array()).cloned())
                    .map(|arr| arr.into_iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default();
                let store = shared.read().link_store.clone();
                let items = store.export_cached_lyrics(&ids);
                let bytes = serde_json::json!({ "items": items }).to_string();
                return write_response(&mut stream, "200 OK", "application/json", bytes.as_bytes());
            }
            _ => return write_response(&mut stream, "404 Not Found", "application/json", br#"{"error":"Not Found"}"#),
        }
    }

    // Optional 6-digit PIN enforcement for legacy `/api/*` routes (bypassed by valid `x-remote-token`)
    if path.starts_with("/api/") && paired_device.is_none() {
        let pin_ok = {
            let guard = shared.read();
            if !guard.config.require_pin {
                true
            } else {
                let provided = pin_header.or_else(|| query_param(query, "pin"));
                provided.as_deref() == Some(guard.config.pin.as_str())
            }
        };
        if !pin_ok {
            return write_response(
                &mut stream,
                "401 Unauthorized",
                "application/json",
                br#"{"error":"pin_required","message":"Valid 6-digit Lokal Link PIN required"}"#,
            );
        }
    }

    match (method, path) {
        ("GET", "/api/events") => {
            serve_sse_events(stream, shared, stop, state_rev)
        }
        ("GET", "/api/state") => {
            let snap = shared.read().enriched_state();
            let body = serde_json::to_vec(&snap).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", "/api/devices") => {
            let payload = {
                let mut guard = shared.write();
                guard.prune_stale_devices();
                let mut connected: Vec<ConnectedDevice> =
                    guard.connected_devices.values().cloned().collect();
                connected.sort_by(|a, b| b.last_seen_ms.cmp(&a.last_seen_ms));
                serde_json::json!({
                    "active_device_id": guard.config.device_id,
                    "device_name": guard.config.device_name,
                    "connected_devices": connected,
                    "audio_outputs": guard.audio_outputs,
                    "upnp_renderers": guard.upnp_renderers,
                })
            };
            let body = serde_json::to_vec(&payload).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("POST", "/api/devices/register") => {
            let mut body = vec![0u8; content_len];
            if content_len > 0 {
                reader.read_exact(&mut body)?;
            }
            if let Ok(req) = serde_json::from_slice::<RegisterDeviceBody>(&body) {
                let count = {
                    let mut guard = shared.write();
                    guard.prune_stale_devices();
                    guard.connected_devices.insert(
                        req.device_id.clone(),
                        ConnectedDevice {
                            device_id: req.device_id,
                            name: req.name,
                            platform: req.platform,
                            last_seen_ms: now_ms(),
                        },
                    );
                    guard.connected_devices.len()
                };
                state_rev.fetch_add(1, Ordering::Release);
                let resp = serde_json::json!({ "ok": true, "connected_count": count });
                let bytes = serde_json::to_vec(&resp).unwrap_or_default();
                write_response(&mut stream, "200 OK", "application/json", &bytes)
            } else {
                write_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json",
                    br#"{"ok":false}"#,
                )
            }
        }
        ("GET", "/api/queue") => {
            let body = serde_json::to_vec(&shared.read().queue).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", "/api/lyrics") => {
            let body = serde_json::to_vec(&shared.read().lyrics).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", "/api/artwork") => {
            let art = shared.read().state.artwork_path.clone();
            serve_artwork_path(&mut stream, art.as_deref())
        }
        ("GET", p) if p.starts_with("/api/artwork/") => {
            let tid = url_decode(p.trim_start_matches("/api/artwork/"));
            let want_full = query_param(query, "full").as_deref() == Some("1");
            let (art, audio_path) = {
                let guard = shared.read();
                let tr = guard.tracks.iter().find(|t| t.id == tid);
                let a = tr.and_then(|t| t.artwork_path.clone()).or_else(|| {
                    if guard.state.track_id.as_deref() == Some(tid.as_str()) {
                        guard.state.artwork_path.clone()
                    } else {
                        None
                    }
                });
                let fp = tr.map(|t| t.file_path.clone());
                (a, fp)
            };
            if want_full {
                if let Some(img) = crate::artwork::load_best_artwork_image(
                    art.as_deref(),
                    audio_path.as_deref(),
                    1024,
                ) {
                    let mut jpeg = Vec::new();
                    let mut cursor = std::io::Cursor::new(&mut jpeg);
                    if img.write_to(&mut cursor, image::ImageFormat::Jpeg).is_ok() {
                        return write_response(&mut stream, "200 OK", "image/jpeg", &jpeg);
                    }
                }
            }
            serve_artwork_path(&mut stream, art.as_deref())
        }
        ("GET", "/api/library") => {
            let q = query_param(query, "q")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let tab = query_param(query, "tab")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let guard = shared.read();
            let hits: Vec<&RemoteTrackSummary> = guard
                .tracks
                .iter()
                .filter(|t| {
                    let tab_ok = match tab.as_str() {
                        "liked" => t.liked,
                        _ => true,
                    };
                    tab_ok
                        && (q.is_empty()
                            || t.title.to_ascii_lowercase().contains(&q)
                            || t.artist.to_ascii_lowercase().contains(&q)
                            || t.album.to_ascii_lowercase().contains(&q))
                })
                .take(120)
                .collect();
            let body = serde_json::to_vec(&hits).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", "/api/albums") => {
            let q = query_param(query, "q")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let guard = shared.read();
            let hits: Vec<&RemoteAlbumSummary> = guard
                .albums
                .iter()
                .filter(|a| {
                    q.is_empty()
                        || a.name.to_ascii_lowercase().contains(&q)
                        || a.artist.to_ascii_lowercase().contains(&q)
                })
                .take(120)
                .collect();
            let body = serde_json::to_vec(&hits).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", "/api/artists") => {
            let q = query_param(query, "q")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let guard = shared.read();
            let hits: Vec<&RemoteArtistSummary> = guard
                .artists
                .iter()
                .filter(|a| q.is_empty() || a.name.to_ascii_lowercase().contains(&q))
                .take(120)
                .collect();
            let body = serde_json::to_vec(&hits).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", "/api/playlists") => {
            let guard = shared.read();
            let body = serde_json::to_vec(&guard.playlists).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", p) if p.starts_with("/api/stream/") => {
            let tid = url_decode(p.trim_start_matches("/api/stream/"));
            let file_path = shared
                .read()
                .tracks
                .iter()
                .find(|t| t.id == tid)
                .map(|t| t.file_path.clone());
            if let Some(fp) = file_path {
                serve_audio_file(&mut stream, Path::new(&fp), range_header.as_deref())
            } else {
                write_response(&mut stream, "404 Not Found", "text/plain", b"Track not found")
            }
        }
        ("POST", "/api/command") => {
            let mut body = vec![0u8; content_len];
            if content_len > 0 {
                reader.read_exact(&mut body)?;
            }
            if let Ok(cmd) = serde_json::from_slice::<RemoteCommand>(&body) {
                let _ = tx.send(cmd);
                write_response(&mut stream, "200 OK", "application/json", br#"{"ok":true}"#)
            } else {
                write_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json",
                    br#"{"ok":false}"#,
                )
            }
        }
        ("POST", "/api/handoff/pull") => {
            // Pause Desktop cleanly and return full playback + queue payload for instant takeover
            let _ = tx.send(RemoteCommand::HandoffPull);
            let payload = {
                let guard = shared.read();
                let st = guard.enriched_state();
                let queue_items: Vec<serde_json::Value> = guard
                    .queue
                    .items
                    .iter()
                    .map(|q| {
                        serde_json::json!({
                            "queue_index": q.queue_index,
                            "track_id": q.track_id,
                            "title": q.title,
                            "artist": q.artist,
                            "album": q.album,
                            "duration_secs": q.duration_secs,
                            "quality": q.quality,
                            "is_current": q.is_current,
                            "stream_url": format!("{}/api/stream/{}", guard.base_url, q.track_id),
                            "artwork_url": format!("{}/api/artwork/{}", guard.base_url, q.track_id),
                        })
                    })
                    .collect();
                serde_json::json!({
                    "track_id": st.track_id,
                    "title": st.title,
                    "artist": st.artist,
                    "album": st.album,
                    "quality": st.quality,
                    "position_ms": (st.position_secs.max(0.0) * 1000.0) as u64,
                    "duration_ms": (st.duration_secs.max(0.0) * 1000.0) as u64,
                    "was_playing": st.playing,
                    "shuffle": st.shuffle,
                    "repeat": st.repeat,
                    "stream_url": st.stream_url,
                    "artwork_url": st.artwork_url,
                    "queue": queue_items,
                })
            };
            let body = serde_json::to_vec(&payload).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("POST", "/api/handoff/push") => {
            let mut body = vec![0u8; content_len];
            if content_len > 0 {
                reader.read_exact(&mut body)?;
            }
            if let Ok(req) = serde_json::from_slice::<HandoffPushBody>(&body) {
                let _ = tx.send(RemoteCommand::HandoffPush {
                    track_id: req.track_id,
                    title: req.title,
                    artist: req.artist,
                    position_ms: req.position_ms,
                    play: req.play,
                });
                write_response(&mut stream, "200 OK", "application/json", br#"{"ok":true}"#)
            } else {
                write_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json",
                    br#"{"ok":false}"#,
                )
            }
        }
        _ => write_response(&mut stream, "404 Not Found", "text/plain", b"Not Found"),
    }
}

fn serve_sse_events(
    mut stream: TcpStream,
    shared: Arc<RwLock<SharedRemoteData>>,
    stop: Arc<AtomicBool>,
    state_rev: Arc<AtomicU64>,
) -> std::io::Result<()> {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let hdr = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\n\r\n";
    stream.write_all(hdr.as_bytes())?;
    stream.flush()?;

    let mut last_rev = 0u64;
    let mut last_push = std::time::Instant::now() - Duration::from_secs(5);

    while !stop.load(Ordering::Acquire) {
        let cur_rev = state_rev.load(Ordering::Acquire);
        if cur_rev != last_rev || last_push.elapsed() >= Duration::from_secs(2) {
            let snap = shared.read().enriched_state();
            if let Ok(json) = serde_json::to_string(&snap) {
                let msg = format!("event: state\ndata: {json}\n\n");
                if stream.write_all(msg.as_bytes()).is_err() || stream.flush().is_err() {
                    break;
                }
            }
            last_rev = cur_rev;
            last_push = std::time::Instant::now();
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

fn serve_artwork_path(stream: &mut TcpStream, art: Option<&str>) -> std::io::Result<()> {
    if let Some(p) = art {
        if let Ok(bytes) = std::fs::read(p) {
            let lower = p.to_ascii_lowercase();
            let mime = if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
                "image/jpeg"
            } else if lower.ends_with(".webp") {
                "image/webp"
            } else {
                "image/png"
            };
            return write_response(stream, "200 OK", mime, &bytes);
        }
    }
    write_response(stream, "404 Not Found", "text/plain", b"No artwork")
}

fn serve_audio_file(
    stream: &mut TcpStream,
    path: &Path,
    range: Option<&str>,
) -> std::io::Result<()> {
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return write_response(stream, "404 Not Found", "text/plain", b"Missing file"),
    };
    let len = file.metadata()?.len();
    let mime = match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    };

    if let Some(r) = range.and_then(|s| s.strip_prefix("bytes=")) {
        let (start_s, end_s) = r.split_once('-').unwrap_or((r, ""));
        let start = start_s
            .parse::<u64>()
            .unwrap_or(0)
            .min(len.saturating_sub(1));
        let end = end_s
            .parse::<u64>()
            .ok()
            .unwrap_or(len.saturating_sub(1))
            .min(len.saturating_sub(1));
        let chunk_len = end.saturating_sub(start) + 1;
        file.seek(SeekFrom::Start(start))?;
        let hdr = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{len}\r\nContent-Length: {chunk_len}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(hdr.as_bytes())?;
        let mut limited = file.take(chunk_len);
        std::io::copy(&mut limited, stream)?;
        return Ok(());
    }

    let hdr = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nContent-Length: {len}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(hdr.as_bytes())?;
    std::io::copy(&mut file, stream)?;
    Ok(())
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes())?;
    stream.write_all(body)
}

fn query_param(query: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix(&prefix))
        .map(url_decode)
}

fn url_decode(s: &str) -> String {
    let mut bytes = Vec::with_capacity(s.len());
    let raw = s.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Ok(hex) = std::str::from_utf8(&raw[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    bytes.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if raw[i] == b'+' {
            bytes.push(b' ');
            i += 1;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Morneye-inspired Mobile Web Remote PWA (zero external CDNs, 60fps SSE interpolation,
/// dynamic blurred ambient artwork, synced lyrics, queue manager, library browser,
/// and 1-tap seamless multi-device Handoff).
const REMOTE_HTML: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,viewport-fit=cover">
<meta name="theme-color" content="#0a0a0e">
<meta name="apple-mobile-web-app-capable" content="yes">
<title>Lokal Link</title>
<style>
  :root{--bg:#09090d;--glass:rgba(20,20,28,.66);--glass2:rgba(32,32,44,.72);--b:rgba(255,255,255,.11);--t:#f5f5fa;--m:rgba(235,235,245,.62);--m2:rgba(235,235,245,.36);--a:#e8ff57;--afg:#0a0a0e;--green:#3ddc84;--red:#ff5c72;--purple:#8b78ff}
  *{box-sizing:border-box;-webkit-tap-highlight-color:transparent;font-family:-apple-system,BlinkMacSystemFont,"SF Pro Display",Inter,Segoe UI,Roboto,sans-serif}
  html,body{margin:0;padding:0;height:100%;background:var(--bg);color:var(--t);overflow:hidden}
  /* Ambient crossfading artwork backdrop */
  .bg-wrap{position:fixed;inset:0;z-index:0;overflow:hidden;background:radial-gradient(circle at 25% 15%,#1d1736 0%,#09090d 72%)}
  .bg-img{position:absolute;inset:-48px;width:calc(100% + 96px);height:calc(100% + 96px);object-fit:cover;filter:blur(54px) saturate(1.7) brightness(.42);opacity:0;transition:opacity .9s ease}
  .bg-img.show{opacity:1}
  .bg-scrim{position:absolute;inset:0;background:linear-gradient(180deg,rgba(9,9,13,.45) 0%,rgba(9,9,13,.62) 55%,rgba(9,9,13,.94) 100%)}

  /* App shell */
  .app{position:relative;z-index:1;display:flex;flex-direction:column;height:100%;max-width:520px;margin:0 auto}
  .topbar{display:flex;align-items:center;justify-content:space-between;padding:12px 16px 8px;gap:10px;flex-shrink:0}
  .brand{display:flex;align-items:center;gap:8px;font-weight:800;font-size:13px;letter-spacing:.04em}
  .dot{width:8px;height:8px;border-radius:99px;background:var(--m2);transition:background .3s}
  .dot.ok{background:var(--green);box-shadow:0 0 10px var(--green)}
  .dot.warn{background:#ffb84d}
  .dev-pill{display:flex;align-items:center;gap:7px;padding:7px 12px;border-radius:999px;background:var(--glass2);border:1px solid var(--b);backdrop-filter:blur(18px);-webkit-backdrop-filter:blur(18px);color:var(--t);font-size:12px;font-weight:600;cursor:pointer;max-width:230px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
  .dev-pill.handoff{border-color:var(--a);color:var(--a)}

  /* Pages */
  .main{flex:1;min-height:0;position:relative;overflow:hidden}
  .page{position:absolute;inset:0;overflow-y:auto;padding:8px 18px 24px;display:none;flex-direction:column;gap:14px;-webkit-overflow-scrolling:touch}
  .page.active{display:flex}

  /* Now Playing */
  .art-stage{position:relative;width:100%;max-width:340px;margin:4px auto 2px;aspect-ratio:1;border-radius:22px;overflow:hidden;box-shadow:0 24px 60px rgba(0,0,0,.6);border:1px solid rgba(255,255,255,.14);background:linear-gradient(135deg,#241c45,#12121a)}
  .art-stage img{width:100%;height:100%;object-fit:cover;display:block;transition:opacity .35s}
  .handoff-banner{display:none;align-items:center;justify-content:space-between;gap:10px;padding:10px 14px;border-radius:14px;background:rgba(232,255,87,.14);border:1px solid rgba(232,255,87,.45);font-size:12px;font-weight:600;color:var(--a)}
  .handoff-banner.show{display:flex}
  .handoff-banner button{padding:6px 12px;border-radius:999px;border:none;background:var(--a);color:var(--afg);font-weight:700;font-size:11px;cursor:pointer}
  .meta-row{display:flex;align-items:center;justify-content:space-between;gap:12px}
  .meta-text{min-width:0;flex:1}
  .badges{display:flex;gap:6px;flex-wrap:wrap;margin-bottom:6px}
  .badge{padding:3px 9px;border-radius:999px;font-size:10px;font-weight:800;letter-spacing:.04em;background:rgba(232,255,87,.15);color:var(--a);border:1px solid rgba(232,255,87,.32)}
  .badge.alt{background:var(--glass2);color:var(--m);border-color:var(--b)}
  .title{font-size:22px;font-weight:800;margin:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;letter-spacing:-.01em}
  .artist{font-size:14px;color:var(--m);margin:3px 0 0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
  .icon-btn{width:42px;height:42px;border-radius:999px;background:var(--glass);border:1px solid var(--b);color:var(--t);font-size:18px;display:flex;align-items:center;justify-content:center;cursor:pointer;flex-shrink:0;transition:transform .12s,border-color .2s,color .2s}
  .icon-btn:active{transform:scale(.92)}
  .icon-btn.on{color:var(--a);border-color:var(--a)}

  /* 60fps Scrubber */
  .scrub-wrap{padding:6px 0 2px}
  .scrub-track{position:relative;height:28px;display:flex;align-items:center;cursor:pointer;touch-action:none}
  .scrub-rail{width:100%;height:5px;border-radius:99px;background:rgba(255,255,255,.18);overflow:hidden}
  .scrub-fill{height:100%;width:0%;background:var(--a);border-radius:99px}
  .scrub-thumb{position:absolute;left:0%;width:15px;height:15px;border-radius:99px;background:#fff;box-shadow:0 2px 10px rgba(0,0,0,.5);transform:translateX(-50%) scale(.85);transition:transform .12s}
  .scrub-track.dragging .scrub-thumb{transform:translateX(-50%) scale(1.2);background:var(--a)}
  .times{display:flex;justify-content:space-between;font-size:11px;font-variant-numeric:tabular-nums;color:var(--m);margin-top:-2px}

  /* Transport */
  .transport{display:flex;align-items:center;justify-content:space-between;max-width:340px;width:100%;margin:2px auto}
  .play-btn{width:66px;height:66px;border-radius:999px;border:none;background:var(--a);color:var(--afg);font-size:24px;font-weight:800;display:flex;align-items:center;justify-content:center;box-shadow:0 12px 32px rgba(232,255,87,.25);cursor:pointer;transition:transform .12s}
  .play-btn:active{transform:scale(.93)}
  .tr-btn{width:46px;height:46px;border-radius:999px;background:var(--glass);border:1px solid var(--b);color:var(--t);font-size:18px;display:flex;align-items:center;justify-content:center;cursor:pointer}
  .tr-btn.on{color:var(--a);border-color:var(--a)}

  /* Volume & Quick Controls */
  .ctrl-card{background:var(--glass);border:1px solid var(--b);border-radius:16px;padding:12px 14px;backdrop-filter:blur(18px);-webkit-backdrop-filter:blur(18px);display:flex;flex-direction:column;gap:10px}
  .vol-row{display:flex;align-items:center;gap:10px}
  input[type=range]{flex:1;accent-color:var(--a);height:4px;cursor:pointer}
  .quick-row{display:flex;gap:8px;flex-wrap:wrap;justify-content:space-between}
  .chip{flex:1;min-width:70px;padding:7px 10px;border-radius:10px;background:var(--glass2);border:1px solid var(--b);color:var(--m);font-size:11.5px;font-weight:700;text-align:center;cursor:pointer}
  .chip.on{background:rgba(232,255,87,.16);border-color:var(--a);color:var(--a)}

  /* Lyrics */
  .lyr-list{display:flex;flex-direction:column;gap:14px;padding:18px 4px 80px}
  .lyr-line{font-size:21px;font-weight:700;line-height:1.35;color:rgba(255,255,255,.35);cursor:pointer;transition:color .2s,transform .2s;transform-origin:left center}
  .lyr-line.past{color:rgba(255,255,255,.22)}
  .lyr-line.active{color:#fff;transform:scale(1.04);text-shadow:0 2px 18px rgba(232,255,87,.25)}

  /* Queue & Library lists */
  .sec-hdr{display:flex;align-items:center;justify-content:space-between;gap:10px}
  .sec-hdr h2{margin:0;font-size:16px;font-weight:800}
  .mini-btn{padding:6px 11px;border-radius:999px;background:var(--glass2);border:1px solid var(--b);color:var(--t);font-size:11.5px;font-weight:600;cursor:pointer}
  .search-input{width:100%;padding:11px 15px;border-radius:999px;border:1px solid var(--b);background:var(--glass2);color:var(--t);font-size:14px;outline:none}
  .search-input:focus{border-color:var(--a)}
  .subtabs{display:flex;gap:6px}
  .subtab{padding:6px 13px;border-radius:999px;background:var(--glass);border:1px solid var(--b);color:var(--m);font-size:12px;font-weight:700;cursor:pointer}
  .subtab.on{background:var(--a);color:var(--afg);border-color:var(--a)}
  .item{display:flex;align-items:center;justify-content:space-between;gap:10px;padding:10px 12px;border-radius:14px;background:var(--glass);border:1px solid var(--b)}
  .item.cur{border-color:var(--a);background:rgba(232,255,87,.1)}
  .item-main{min-width:0;flex:1;cursor:pointer}
  .item-title{font-size:13.5px;font-weight:700;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
  .item-sub{font-size:11.5px;color:var(--m);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;margin-top:2px}
  .item-acts{display:flex;gap:5px;flex-shrink:0}
  .act{padding:6px 9px;border-radius:9px;background:var(--glass2);border:1px solid var(--b);color:var(--t);font-size:11px;font-weight:700;cursor:pointer}
  .act.p{background:var(--a);color:var(--afg);border-color:var(--a)}

  /* Bottom Glass Tab Bar */
  .tabbar{display:flex;gap:4px;padding:8px 12px calc(10px + env(safe-area-inset-bottom));background:rgba(12,12,18,.82);border-top:1px solid var(--b);backdrop-filter:blur(24px);-webkit-backdrop-filter:blur(24px);flex-shrink:0}
  .tab{flex:1;display:flex;flex-direction:column;align-items:center;gap:3px;padding:6px 4px;border-radius:12px;color:var(--m);font-size:10.5px;font-weight:700;cursor:pointer;border:none;background:transparent}
  .tab span.ic{font-size:17px}
  .tab.on{color:var(--a);background:rgba(232,255,87,.1)}

  /* Morneye-Style Devices Bottom Sheet */
  .sheet-backdrop{position:fixed;inset:0;z-index:20;background:rgba(0,0,0,.55);opacity:0;pointer-events:none;transition:opacity .25s}
  .sheet-backdrop.open{opacity:1;pointer-events:auto}
  .sheet{position:fixed;left:50%;bottom:0;z-index:21;width:100%;max-width:520px;max-height:82vh;overflow-y:auto;background:rgba(16,16,24,.94);backdrop-filter:blur(32px);-webkit-backdrop-filter:blur(32px);border:1px solid var(--b);border-bottom:none;border-radius:26px 26px 0 0;padding:12px 18px calc(22px + env(safe-area-inset-bottom));transform:translate(-50%,105%);transition:transform .38s cubic-bezier(.22,1,.36,1)}
  .sheet.open{transform:translate(-50%,0)}
  .sheet-grab{width:42px;height:4px;border-radius:99px;background:rgba(255,255,255,.22);margin:0 auto 12px}
  .sheet-title{display:flex;align-items:center;justify-content:space-between;margin-bottom:14px}
  .sheet-title h3{margin:0;font-size:17px;font-weight:800}
  .handoff-cta{width:100%;padding:14px 16px;border-radius:16px;border:none;background:linear-gradient(135deg,#e8ff57,#b6ff47);color:#0a0a0e;font-size:14px;font-weight:800;cursor:pointer;display:flex;align-items:center;justify-content:center;gap:8px;box-shadow:0 10px 28px rgba(232,255,87,.22);margin-bottom:14px}
  .handoff-cta.back{background:linear-gradient(135deg,#8b78ff,#58a6ff);color:#fff}
  .sheet-sec{margin-top:12px}
  .sheet-sec h4{margin:0 0 8px;font-size:10.5px;letter-spacing:.08em;color:var(--m2);text-transform:uppercase}
  .dev-row{display:flex;align-items:center;justify-content:space-between;padding:11px 13px;border-radius:13px;background:rgba(255,255,255,.05);border:1px solid var(--b);margin-bottom:7px;cursor:pointer}
  .dev-row.on{border-color:var(--a);background:rgba(232,255,87,.1)}
  .dev-row strong{font-size:13px;display:block}
  .dev-row small{font-size:11px;color:var(--m)}

  /* PIN Modal */
  .pin-modal{position:fixed;inset:0;z-index:40;background:rgba(8,8,12,.92);backdrop-filter:blur(24px);display:none;align-items:center;justify-content:center;padding:24px}
  .pin-modal.open{display:flex}
  .pin-card{width:100%;max-width:340px;background:var(--glass2);border:1px solid var(--b);border-radius:22px;padding:22px;text-align:center}
  .pin-card h3{margin:0 0 6px}
  .pin-card p{margin:0 0 16px;font-size:13px;color:var(--m)}
  .pin-input{width:100%;padding:13px;border-radius:14px;border:1px solid var(--b);background:rgba(0,0,0,.4);color:var(--a);font-size:24px;letter-spacing:.35em;text-align:center;font-weight:800;outline:none;margin-bottom:12px}
  .pin-err{color:var(--red);font-size:12px;min-height:18px;margin-bottom:8px}
</style>
</head>
<body>
<div class="bg-wrap">
  <img id="bgA" class="bg-img" alt="">
  <img id="bgB" class="bg-img" alt="">
  <div class="bg-scrim"></div>
</div>

<div class="app">
  <header class="topbar">
    <div class="brand"><span id="sseDot" class="dot"></span><span>LOKAL LINK</span></div>
    <button id="devPill" class="dev-pill" onclick="openSheet()">📡 <span id="devPillText">Connecting…</span></button>
  </header>

  <main class="main">
    <!-- TAB 1: NOW PLAYING -->
    <section id="p-now" class="page active">
      <div id="handoffBanner" class="handoff-banner">
        <span>📱 Playing on This Phone</span>
        <button onclick="handBackToDesktop()">Send Back to Desktop</button>
      </div>
      <div class="art-stage"><img id="art" src="" alt="" onerror="this.style.opacity=0"></div>
      <div class="meta-row">
        <div class="meta-text">
          <div class="badges">
            <span id="qual" class="badge">LOKAL LINK v2</span>
            <span id="speedBadge" class="badge alt" style="display:none">1.0×</span>
            <span id="eqBadge" class="badge alt" style="display:none">EQ ON</span>
          </div>
          <h1 id="title" class="title">Connecting…</h1>
          <div id="artist" class="artist">Lokal Desktop</div>
        </div>
        <button id="likeBtn" class="icon-btn" onclick="cmd({cmd:'toggle_like'})">♡</button>
      </div>

      <div class="scrub-wrap">
        <div id="scrubTrack" class="scrub-track">
          <div class="scrub-rail"><div id="scrubFill" class="scrub-fill"></div></div>
          <div id="scrubThumb" class="scrub-thumb"></div>
        </div>
        <div class="times"><span id="pos">0:00</span><span id="dur">0:00</span></div>
      </div>

      <div class="transport">
        <button id="shuf" class="tr-btn" onclick="cmd({cmd:'toggle_shuffle'})">⇄</button>
        <button class="tr-btn" onclick="onPrev()">⏮</button>
        <button id="play" class="play-btn" onclick="onTogglePlay()">▶</button>
        <button class="tr-btn" onclick="onNext()">⏭</button>
        <button id="rep" class="tr-btn" onclick="cmd({cmd:'cycle_repeat'})">↻</button>
      </div>

      <div class="ctrl-card">
        <div class="vol-row">
          <span style="font-size:15px">🔊</span>
          <input id="vol" type="range" min="0" max="150" value="85" oninput="onVolumeInput(this.value)">
          <span id="volLbl" style="font-size:11.5px;color:var(--m);width:38px;text-align:right">85%</span>
        </div>
        <div class="quick-row">
          <button id="eqBtn" class="chip" onclick="cmd({cmd:'set_eq_enabled',enabled:!state.eq_enabled})">⚡ EQ</button>
          <button id="spdBtn" class="chip" onclick="cycleSpeed()">⏱ 1.0×</button>
          <button class="chip" onclick="openSheet()">📡 Devices</button>
        </div>
      </div>
    </section>

    <!-- TAB 2: LYRICS -->
    <section id="p-lyrics" class="page">
      <div class="sec-hdr">
        <h2>Synced Lyrics</h2>
        <span id="lyrStatus" class="mini-btn">—</span>
      </div>
      <div id="lyrList" class="lyr-list"></div>
    </section>

    <!-- TAB 3: UP NEXT -->
    <section id="p-queue" class="page">
      <div class="sec-hdr">
        <h2 id="queueHdr">Up Next</h2>
        <button class="mini-btn" onclick="cmd({cmd:'queue_clear'}).then(loadQueue)">Clear</button>
      </div>
      <div id="queueList" style="display:flex;flex-direction:column;gap:8px;padding-bottom:24px"></div>
    </section>

    <!-- TAB 4: LIBRARY -->
    <section id="p-library" class="page">
      <input id="libQuery" class="search-input" placeholder="Search tracks, albums, playlists…" oninput="debouncedLib()">
      <div class="subtabs">
        <button id="st-tracks" class="subtab on" onclick="setLibTab('tracks')">Tracks</button>
        <button id="st-albums" class="subtab" onclick="setLibTab('albums')">Albums</button>
        <button id="st-playlists" class="subtab" onclick="setLibTab('playlists')">Playlists</button>
      </div>
      <div id="libList" style="display:flex;flex-direction:column;gap:8px;padding-bottom:24px"></div>
    </section>
  </main>

  <nav class="tabbar">
    <button id="t-now" class="tab on" onclick="switchTab('now')"><span class="ic">◉</span>Now Playing</button>
    <button id="t-lyrics" class="tab" onclick="switchTab('lyrics')"><span class="ic">♪</span>Lyrics</button>
    <button id="t-queue" class="tab" onclick="switchTab('queue')"><span class="ic">≡</span>Up Next</button>
    <button id="t-library" class="tab" onclick="switchTab('library')"><span class="ic">♫</span>Library</button>
  </nav>
</div>

<!-- Morneye-Style Devices Bottom Sheet -->
<div id="sheetBg" class="sheet-backdrop" onclick="closeSheet()"></div>
<div id="sheet" class="sheet">
  <div class="sheet-grab"></div>
  <div class="sheet-title">
    <h3>Devices & Handoff</h3>
    <button class="mini-btn" onclick="closeSheet()">Done</button>
  </div>
  <button id="handoffBtn" class="handoff-cta" onclick="toggleHandoff()">📱 Hand Off to This Phone</button>
  <div class="sheet-sec">
    <h4>Desktop Audio Outputs</h4>
    <div id="sheetOutputs"></div>
  </div>
  <div class="sheet-sec">
    <h4>Connected Devices</h4>
    <div id="sheetConnected"></div>
  </div>
  <div class="sheet-sec">
    <h4>UPnP / DLNA Cast Speakers</h4>
    <div id="sheetUpnp"></div>
  </div>
</div>

<!-- PIN Modal -->
<div id="pinModal" class="pin-modal">
  <div class="pin-card">
    <h3>Enter Pairing PIN</h3>
    <p>Enter the 6-digit PIN shown in Lokal Desktop → Link & Remote.</p>
    <input id="pinInput" class="pin-input" maxlength="6" inputmode="numeric" placeholder="000000">
    <div id="pinErr" class="pin-err"></div>
    <button class="handoff-cta" style="margin:0" onclick="submitPin()">Unlock Remote</button>
  </div>
</div>

<audio id="localAudio" preload="auto"></audio>

<script>
const DEVICE_ID = localStorage.getItem('lokal_link_dev_id') || ('web-' + Math.random().toString(36).slice(2, 10));
localStorage.setItem('lokal_link_dev_id', DEVICE_ID);
let pin = sessionStorage.getItem('lokal_link_pin') || '';
let state = { playing:false, position_secs:0, duration_secs:0, playback_speed:1, server_time_ms:Date.now(), volume:0.85, device_name:'Lokal Desktop' };
let stateReceivedAt = performance.now();
let lastTrackId = '', lastArtRev = 0, bgToggle = false;
let dragging = false, dragRatio = 0;
let curTab = 'now', libTab = 'tracks', libTimer = null;
let lyricsDoc = { track_id:null, synced:false, lines:[] }, lastActiveLyr = -1;
let handoffActive = false, handoffTrack = null, handoffQueue = [];
let sse = null, volDragging = false;
const localAudio = document.getElementById('localAudio');

const fmt = s => { s = Math.max(0, Math.floor(s || 0)); return Math.floor(s/60) + ':' + String(s%60).padStart(2,'0'); };
const esc = s => String(s||'').replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const withPin = u => pin ? (u + (u.includes('?') ? '&' : '?') + 'pin=' + encodeURIComponent(pin)) : u;

async function api(path, opts = {}) {
  const headers = Object.assign({}, opts.headers || {});
  if (pin) headers['X-Lokal-Pin'] = pin;
  const r = await fetch(path, Object.assign({}, opts, { headers }));
  if (r.status === 401) {
    document.getElementById('pinModal').classList.add('open');
    throw new Error('pin_required');
  }
  return r;
}

async function cmd(body) {
  try {
    await api('/api/command', { method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify(body) });
  } catch {}
}

function submitPin() {
  pin = document.getElementById('pinInput').value.trim();
  if (pin.length !== 6) { document.getElementById('pinErr').textContent = 'Enter all 6 digits'; return; }
  sessionStorage.setItem('lokal_link_pin', pin);
  document.getElementById('pinErr').textContent = '';
  api('/api/state').then(r => r.json()).then(s => {
    document.getElementById('pinModal').classList.remove('open');
    applyState(s);
    connectSse();
    registerDevice();
    loadLibrary();
  }).catch(() => { document.getElementById('pinErr').textContent = 'Incorrect PIN'; });
}

function switchTab(tab) {
  curTab = tab;
  for (const k of ['now','lyrics','queue','library']) {
    document.getElementById('p-'+k).classList.toggle('active', k === tab);
    document.getElementById('t-'+k).classList.toggle('on', k === tab);
  }
  if (tab === 'lyrics') loadLyrics();
  if (tab === 'queue') loadQueue();
  if (tab === 'library') loadLibrary();
}

function setLibTab(t) {
  libTab = t;
  for (const k of ['tracks','albums','playlists']) document.getElementById('st-'+k).classList.toggle('on', k === t);
  loadLibrary();
}

function debouncedLib() { clearTimeout(libTimer); libTimer = setTimeout(loadLibrary, 140); }

function applyState(s) {
  state = s;
  stateReceivedAt = performance.now();
  const playing = handoffActive ? !localAudio.paused : !!s.playing;
  const title = handoffActive && handoffTrack ? handoffTrack.title : (s.title || 'Ready to Play');
  const artist = handoffActive && handoffTrack ? handoffTrack.artist : (s.artist || 'Lokal Desktop');
  const album = handoffActive && handoffTrack ? handoffTrack.album : (s.album || '');

  document.getElementById('title').textContent = title;
  document.getElementById('artist').textContent = artist + (album ? ' · ' + album : '');
  document.getElementById('qual').textContent = s.is_live ? '● LIVE RADIO' : (s.quality || 'LOKAL LINK');
  document.getElementById('play').textContent = playing ? '❚❚' : '▶';
  document.getElementById('likeBtn').textContent = s.liked ? '♥' : '♡';
  document.getElementById('likeBtn').classList.toggle('on', !!s.liked);
  document.getElementById('shuf').classList.toggle('on', !!s.shuffle);
  document.getElementById('rep').classList.toggle('on', s.repeat && s.repeat !== 'off');
  document.getElementById('rep').textContent = s.repeat === 'one' ? '↻1' : '↻';
  document.getElementById('eqBtn').classList.toggle('on', !!s.eq_enabled);
  document.getElementById('eqBadge').style.display = s.eq_enabled ? '' : 'none';
  const spd = Number(s.playback_speed || 1);
  document.getElementById('spdBtn').textContent = '⏱ ' + spd.toFixed(2).replace(/\.00$/,'') + '×';
  document.getElementById('speedBadge').textContent = spd + '×';
  document.getElementById('speedBadge').style.display = Math.abs(spd - 1) > 0.02 ? '' : 'none';

  const devPill = document.getElementById('devPill');
  devPill.classList.toggle('handoff', handoffActive);
  document.getElementById('devPillText').textContent = handoffActive ? 'Playing on: This Phone' : ('Playing on: ' + (s.device_name || 'Lokal Desktop'));

  if (!volDragging) {
    const pct = Math.round((handoffActive ? localAudio.volume : (s.volume || 0)) * 100);
    document.getElementById('vol').value = pct;
    document.getElementById('volLbl').textContent = pct + '%';
  }

  const tid = s.track_id || '';
  const artRev = s.artwork_rev || 0;
  if (tid !== lastTrackId || artRev !== lastArtRev) {
    lastTrackId = tid;
    lastArtRev = artRev;
    const artUrl = withPin(tid ? ('/api/artwork/' + encodeURIComponent(tid) + '?v=' + artRev) : ('/api/artwork?v=' + artRev));
    const artEl = document.getElementById('art');
    artEl.style.opacity = 1;
    artEl.src = artUrl;
    const nextBg = document.getElementById(bgToggle ? 'bgA' : 'bgB');
    const prevBg = document.getElementById(bgToggle ? 'bgB' : 'bgA');
    bgToggle = !bgToggle;
    nextBg.onload = () => { nextBg.classList.add('show'); prevBg.classList.remove('show'); };
    nextBg.onerror = () => { nextBg.classList.remove('show'); };
    nextBg.src = artUrl;
    if (curTab === 'lyrics') loadLyrics();
    if (curTab === 'queue') loadQueue();
  }
}

function interpolatedPosition() {
  if (handoffActive) return localAudio.currentTime || 0;
  let pos = Number(state.position_secs || 0);
  if (state.playing && !state.is_live) {
    const dt = (performance.now() - stateReceivedAt) / 1000;
    pos += dt * Number(state.playback_speed || 1);
  }
  const dur = Number(state.duration_secs || 0);
  if (dur > 0) pos = Math.min(pos, dur);
  return Math.max(0, pos);
}

function frameLoop() {
  const dur = handoffActive ? (localAudio.duration || (handoffTrack ? handoffTrack.duration_ms/1000 : 0)) : Number(state.duration_secs || 0);
  const pos = dragging ? (dragRatio * dur) : interpolatedPosition();
  const pct = state.is_live ? 100 : (dur > 0.1 ? Math.min(100, Math.max(0, (pos / dur) * 100)) : 0);
  document.getElementById('scrubFill').style.width = pct + '%';
  document.getElementById('scrubThumb').style.left = pct + '%';
  document.getElementById('pos').textContent = fmt(pos);
  document.getElementById('dur').textContent = state.is_live ? 'LIVE' : fmt(dur);

  // Sync active lyric line at 60fps
  if (curTab === 'lyrics' && lyricsDoc.synced && lyricsDoc.lines.length) {
    const ms = pos * 1000;
    let activeIdx = -1;
    for (let i = 0; i < lyricsDoc.lines.length; i++) {
      const t = lyricsDoc.lines[i].time_ms;
      if (t !== null && t !== undefined && t <= ms + 120) activeIdx = i;
    }
    if (activeIdx !== lastActiveLyr) {
      lastActiveLyr = activeIdx;
      const nodes = document.querySelectorAll('#lyrList .lyr-line');
      nodes.forEach((n, idx) => {
        n.classList.toggle('active', idx === activeIdx);
        n.classList.toggle('past', activeIdx >= 0 && idx < activeIdx);
      });
      if (activeIdx >= 0 && nodes[activeIdx]) {
        nodes[activeIdx].scrollIntoView({ behavior:'smooth', block:'center' });
      }
    }
  }
  requestAnimationFrame(frameLoop);
}

// Smooth touch + mouse scrub bar
const scrubTrack = document.getElementById('scrubTrack');
function ratioFromEv(e) {
  const rect = scrubTrack.getBoundingClientRect();
  const clientX = e.touches ? e.touches[0].clientX : e.clientX;
  return Math.max(0, Math.min(1, (clientX - rect.left) / Math.max(1, rect.width)));
}
function startScrub(e) {
  if (state.is_live) return;
  dragging = true;
  dragRatio = ratioFromEv(e);
  scrubTrack.classList.add('dragging');
}
function moveScrub(e) { if (!dragging) return; dragRatio = ratioFromEv(e); }
function endScrub() {
  if (!dragging) return;
  dragging = false;
  scrubTrack.classList.remove('dragging');
  const dur = handoffActive ? (localAudio.duration || 0) : Number(state.duration_secs || 0);
  if (dur > 0) {
    const secs = dragRatio * dur;
    if (handoffActive) { localAudio.currentTime = secs; }
    else { state.position_secs = secs; stateReceivedAt = performance.now(); cmd({cmd:'seek', secs}); }
  }
}
scrubTrack.addEventListener('mousedown', startScrub);
window.addEventListener('mousemove', moveScrub);
window.addEventListener('mouseup', endScrub);
scrubTrack.addEventListener('touchstart', startScrub, {passive:true});
window.addEventListener('touchmove', moveScrub, {passive:true});
window.addEventListener('touchend', endScrub);

function onVolumeInput(v) {
  volDragging = true;
  document.getElementById('volLbl').textContent = v + '%';
  if (handoffActive) localAudio.volume = Math.min(1, v / 100);
  else cmd({cmd:'volume', volume: v / 100});
  clearTimeout(window._vt);
  window._vt = setTimeout(() => { volDragging = false; }, 220);
}

function cycleSpeed() {
  const speeds = [0.75, 1.0, 1.25, 1.5, 2.0];
  const cur = Number(state.playback_speed || 1);
  const idx = speeds.findIndex(x => Math.abs(x - cur) < 0.05);
  const next = speeds[(idx + 1) % speeds.length];
  cmd({cmd:'set_speed', speed: next});
}

function onTogglePlay() {
  if (handoffActive) {
    if (localAudio.paused) localAudio.play(); else localAudio.pause();
    document.getElementById('play').textContent = localAudio.paused ? '▶' : '❚❚';
  } else cmd({cmd:'toggle'});
}
function onNext() { cmd({cmd:'next'}); }
function onPrev() { cmd({cmd:'previous'}); }

async function loadLyrics() {
  try {
    const doc = await (await api('/api/lyrics')).json();
    lyricsDoc = doc;
    lastActiveLyr = -1;
    document.getElementById('lyrStatus').textContent = doc.synced ? 'SYNCED' : (doc.lines && doc.lines.length ? 'PLAIN' : 'NONE');
    const el = document.getElementById('lyrList');
    if (!doc.lines || !doc.lines.length) {
      el.innerHTML = '<div style="color:var(--m);padding:40px 0;text-align:center">No lyrics loaded for this track yet.</div>';
      return;
    }
    el.innerHTML = doc.lines.map((l, i) => {
      const seekJs = l.time_ms != null ? `onclick="seekMs(${l.time_ms})"` : '';
      return `<div class="lyr-line" ${seekJs}>${esc(l.text)}</div>`;
    }).join('');
  } catch {}
}
function seekMs(ms) {
  const secs = ms / 1000;
  if (handoffActive) localAudio.currentTime = secs;
  else { state.position_secs = secs; stateReceivedAt = performance.now(); cmd({cmd:'seek', secs}); }
}

async function loadQueue() {
  try {
    const q = await (await api('/api/queue')).json();
    const items = q.items || [];
    document.getElementById('queueHdr').textContent = `Up Next (${items.length})`;
    const el = document.getElementById('queueList');
    if (!items.length) {
      el.innerHTML = '<div style="color:var(--m);padding:32px 0;text-align:center">Queue is empty</div>';
      return;
    }
    el.innerHTML = items.map((it, idx) => `
      <div class="item ${it.is_current ? 'cur' : ''}">
        <div class="item-main" onclick="cmd({cmd:'queue_jump',queue_index:${it.queue_index}}).then(()=>setTimeout(loadQueue,150))">
          <div class="item-title">${it.is_current ? '▶ ' : ''}${esc(it.title)}</div>
          <div class="item-sub">${esc(it.artist)} · ${esc(it.album)}</div>
        </div>
        <div class="item-acts">
          ${idx > 0 ? `<button class="act" onclick="cmd({cmd:'queue_move',from:${it.queue_index},to:${it.queue_index-1}}).then(()=>setTimeout(loadQueue,120))">▲</button>` : ''}
          ${idx + 1 < items.length ? `<button class="act" onclick="cmd({cmd:'queue_move',from:${it.queue_index},to:${it.queue_index+1}}).then(()=>setTimeout(loadQueue,120))">▼</button>` : ''}
          <button class="act" onclick="cmd({cmd:'queue_remove',queue_index:${it.queue_index}}).then(()=>setTimeout(loadQueue,120))">✕</button>
        </div>
      </div>`).join('');
  } catch {}
}

async function loadLibrary() {
  const q = encodeURIComponent(document.getElementById('libQuery').value || '');
  const el = document.getElementById('libList');
  try {
    if (libTab === 'tracks') {
      const rows = await (await api('/api/library?q=' + q)).json();
      el.innerHTML = rows.slice(0, 60).map(t => `
        <div class="item">
          <div class="item-main" onclick="cmd({cmd:'play_track_id',track_id:${JSON.stringify(t.id)}})">
            <div class="item-title">${esc(t.title)}</div>
            <div class="item-sub">${esc(t.artist)} · ${esc(t.album)} · ${esc(t.quality)}</div>
          </div>
          <div class="item-acts">
            <button class="act p" onclick="cmd({cmd:'play_track_id',track_id:${JSON.stringify(t.id)}})">▶</button>
            <button class="act" onclick="cmd({cmd:'queue_next',track_id:${JSON.stringify(t.id)}})">+Next</button>
          </div>
        </div>`).join('') || '<div style="color:var(--m);padding:24px;text-align:center">No matching tracks</div>';
    } else if (libTab === 'albums') {
      const rows = await (await api('/api/albums?q=' + q)).json();
      el.innerHTML = rows.slice(0, 60).map(a => `
        <div class="item">
          <div class="item-main" onclick="if(${JSON.stringify(a.first_track_id)}) cmd({cmd:'play_track_id',track_id:${JSON.stringify(a.first_track_id)}})">
            <div class="item-title">${esc(a.name)}</div>
            <div class="item-sub">${esc(a.artist)} · ${a.track_count} tracks</div>
          </div>
          <div class="item-acts">
            <button class="act p" onclick="if(${JSON.stringify(a.first_track_id)}) cmd({cmd:'play_track_id',track_id:${JSON.stringify(a.first_track_id)}})">▶</button>
          </div>
        </div>`).join('') || '<div style="color:var(--m);padding:24px;text-align:center">No albums found</div>';
    } else {
      const rows = await (await api('/api/playlists')).json();
      el.innerHTML = rows.map(pl => `
        <div class="item">
          <div class="item-main" onclick="if(${JSON.stringify(pl.track_ids && pl.track_ids[0])}) cmd({cmd:'play_track_id',track_id:${JSON.stringify(pl.track_ids && pl.track_ids[0])}})">
            <div class="item-title">${esc(pl.name)}</div>
            <div class="item-sub">${pl.track_count} tracks</div>
          </div>
          <div class="item-acts">
            <button class="act p" onclick="if(${JSON.stringify(pl.track_ids && pl.track_ids[0])}) cmd({cmd:'play_track_id',track_id:${JSON.stringify(pl.track_ids && pl.track_ids[0])}})">▶</button>
          </div>
        </div>`).join('') || '<div style="color:var(--m);padding:24px;text-align:center">No playlists yet</div>';
    }
  } catch {}
}

/* Morneye-Style Devices Sheet + Handoff */
async function openSheet() {
  document.getElementById('sheetBg').classList.add('open');
  document.getElementById('sheet').classList.add('open');
  updateHandoffUi();
  try {
    const d = await (await api('/api/devices')).json();
    document.getElementById('sheetOutputs').innerHTML = (d.audio_outputs || []).map(o => `
      <div class="dev-row ${o.is_active ? 'on' : ''}" onclick="cmd({cmd:'select_output',name:${JSON.stringify(o.name)}}).then(()=>setTimeout(openSheet,250))">
        <div><strong>🔊 ${esc(o.name)}</strong><small>${o.is_default ? 'System Default' : 'Desktop Audio Output'}</small></div>
        <span style="color:${o.is_active ? 'var(--a)' : 'var(--m)'};font-weight:700;font-size:12px">${o.is_active ? '● Active' : 'Select'}</span>
      </div>`).join('') || '<div style="color:var(--m);font-size:12px">No outputs reported</div>';

    document.getElementById('sheetConnected').innerHTML = (d.connected_devices || []).map(c => `
      <div class="dev-row">
        <div><strong>📱 ${esc(c.name)}</strong><small>${esc(c.platform)}</small></div>
        <span style="color:var(--green);font-size:11px;font-weight:700">● Online</span>
      </div>`).join('') || '<div style="color:var(--m);font-size:12px">Only this device</div>';

    document.getElementById('sheetUpnp').innerHTML = (d.upnp_renderers || []).map(u => `
      <div class="dev-row ${u.is_active ? 'on' : ''}" onclick="cmd({cmd:'cast_upnp',device_id:${JSON.stringify(u.id)}}).then(closeSheet)">
        <div><strong>⎚ ${esc(u.name)}</strong><small>UPnP / DLNA Speaker</small></div>
        <span style="color:var(--a);font-size:11.5px;font-weight:700">${u.is_active ? '● Casting' : 'Cast'}</span>
      </div>`).join('') || '<div style="color:var(--m);font-size:12px">Scan UPnP speakers on Desktop → Cast & Remote</div>';
  } catch {}
}
function closeSheet() {
  document.getElementById('sheetBg').classList.remove('open');
  document.getElementById('sheet').classList.remove('open');
}
function updateHandoffUi() {
  const btn = document.getElementById('handoffBtn');
  const ban = document.getElementById('handoffBanner');
  ban.classList.toggle('show', handoffActive);
  if (handoffActive) {
    btn.classList.add('back');
    btn.textContent = '🖥 Hand Back to ' + (state.device_name || 'Desktop');
  } else {
    btn.classList.remove('back');
    btn.textContent = '📱 Hand Off to This Phone';
  }
}
async function toggleHandoff() {
  if (handoffActive) return handBackToDesktop();
  try {
    const data = await (await api('/api/handoff/pull', { method:'POST' })).json();
    if (!data.stream_url) { alert('Play a local track on Desktop first to hand off.'); return; }
    handoffTrack = data;
    handoffQueue = data.queue || [];
    handoffActive = true;
    localAudio.src = withPin(data.stream_url);
    localAudio.currentTime = (data.position_ms || 0) / 1000;
    await localAudio.play();
    updateHandoffUi();
    applyState(state);
    closeSheet();
  } catch (e) { console.error(e); }
}
async function handBackToDesktop() {
  const posMs = Math.round((localAudio.currentTime || 0) * 1000);
  const wasPlaying = !localAudio.paused;
  localAudio.pause();
  handoffActive = false;
  updateHandoffUi();
  await api('/api/handoff/push', {
    method:'POST',
    headers:{'Content-Type':'application/json'},
    body:JSON.stringify({
      track_id: handoffTrack ? handoffTrack.track_id : state.track_id,
      title: handoffTrack ? handoffTrack.title : state.title,
      artist: handoffTrack ? handoffTrack.artist : state.artist,
      position_ms: posMs,
      play: wasPlaying || true
    })
  });
  closeSheet();
}

async function registerDevice() {
  try {
    const ua = navigator.userAgent;
    const name = /iPhone|iPad/.test(ua) ? 'iOS Browser' : (/Android/.test(ua) ? 'Android Browser' : 'Web Remote');
    await api('/api/devices/register', {
      method:'POST',
      headers:{'Content-Type':'application/json'},
      body:JSON.stringify({ device_id: DEVICE_ID, name, platform: 'web-pwa' })
    });
  } catch {}
}

function connectSse() {
  if (sse) { try { sse.close(); } catch {} }
  const dot = document.getElementById('sseDot');
  dot.className = 'dot warn';
  sse = new EventSource(withPin('/api/events'));
  sse.addEventListener('state', ev => {
    dot.className = 'dot ok';
    try { applyState(JSON.parse(ev.data)); } catch {}
  });
  sse.onerror = () => {
    dot.className = 'dot warn';
    try { sse.close(); } catch {}
    setTimeout(connectSse, 2000);
  };
}

async function boot() {
  try {
    const info = await (await fetch('/api/info')).json();
    if (info.pin_required && !pin) {
      document.getElementById('pinModal').classList.add('open');
      return;
    }
    const s = await (await api('/api/state')).json();
    applyState(s);
    connectSse();
    registerDevice();
    setInterval(registerDevice, 25000);
  } catch {}
}
boot();
requestAnimationFrame(frameLoop);
</script>
</body>
</html>"##;
