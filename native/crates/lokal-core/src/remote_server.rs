use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

pub const DEFAULT_REMOTE_PORT: u16 = 47831;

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
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: String,
    pub artwork_path: Option<String>,
    pub track_id: Option<String>,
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
    PlayTrack { index: usize },
}

#[derive(Default)]
struct SharedRemoteData {
    state: RemoteStateSnapshot,
    tracks: Vec<RemoteTrackSummary>,
}

/// Embedded pure-Rust Phone Remote PWA + Local Media HTTP Server (also feeds UPnP/DLNA casting!).
pub struct RemoteServer {
    port: u16,
    lan_ip: String,
    stop: Arc<AtomicBool>,
    shared: Arc<RwLock<SharedRemoteData>>,
    cmd_rx: Receiver<RemoteCommand>,
    handle: Option<JoinHandle<()>>,
}

impl RemoteServer {
    pub fn start(port: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("0.0.0.0", port))?;
        let actual_port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;

        let lan_ip = detect_lan_ip().unwrap_or_else(|| "127.0.0.1".to_string());
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(RwLock::new(SharedRemoteData::default()));
        let (cmd_tx, cmd_rx) = mpsc::channel();

        let stop_bg = Arc::clone(&stop);
        let shared_bg = Arc::clone(&shared);

        let handle = thread::Builder::new()
            .name("lokal-remote-http".into())
            .spawn(move || {
                while !stop_bg.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let st = Arc::clone(&shared_bg);
                            let tx = cmd_tx.clone();
                            thread::spawn(move || {
                                let _ = handle_connection(stream, st, tx);
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(std::time::Duration::from_millis(35));
                        }
                        Err(_) => break,
                    }
                }
            })?;

        Ok(Self {
            port: actual_port,
            lan_ip,
            stop,
            shared,
            cmd_rx,
            handle: Some(handle),
        })
    }

    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.lan_ip, self.port)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn update_state(&self, state: RemoteStateSnapshot) {
        self.shared.write().state = state;
    }

    pub fn update_library(&self, tracks: Vec<RemoteTrackSummary>) {
        self.shared.write().tracks = tracks;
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
        if let Some(h) = self.handle.take() {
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

fn handle_connection(
    mut stream: TcpStream,
    shared: Arc<RwLock<SharedRemoteData>>,
    tx: Sender<RemoteCommand>,
) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(15)));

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
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            content_len = v.trim().parse().unwrap_or(0).min(64 * 1024);
        } else if let Some(v) = lower.strip_prefix("range:") {
            range_header = Some(v.trim().to_string());
        }
    }

    let (path, query) = raw_path
        .split_once('?')
        .unwrap_or((raw_path, ""));

    match (method, path) {
        ("GET", "/") | ("GET", "/remote") => {
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8", REMOTE_HTML.as_bytes())
        }
        ("GET", "/api/state") => {
            let body = serde_json::to_vec(&shared.read().state).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", "/api/artwork") => {
            let art = shared.read().state.artwork_path.clone();
            if let Some(p) = art {
                if let Ok(bytes) = std::fs::read(&p) {
                    let mime = if p.ends_with(".jpg") || p.ends_with(".jpeg") {
                        "image/jpeg"
                    } else if p.ends_with(".webp") {
                        "image/webp"
                    } else {
                        "image/png"
                    };
                    return write_response(&mut stream, "200 OK", mime, &bytes);
                }
            }
            write_response(&mut stream, "404 Not Found", "text/plain", b"No artwork")
        }
        ("GET", "/api/library") => {
            let q = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("q="))
                .map(url_decode)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let guard = shared.read();
            let hits: Vec<&RemoteTrackSummary> = guard
                .tracks
                .iter()
                .filter(|t| {
                    q.is_empty()
                        || t.title.to_ascii_lowercase().contains(&q)
                        || t.artist.to_ascii_lowercase().contains(&q)
                        || t.album.to_ascii_lowercase().contains(&q)
                })
                .take(80)
                .collect();
            let body = serde_json::to_vec(&hits).unwrap_or_default();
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
                write_response(&mut stream, "400 Bad Request", "application/json", br#"{"ok":false}"#)
            }
        }
        ("OPTIONS", _) => {
            let hdr = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET,POST,OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n\r\n";
            stream.write_all(hdr.as_bytes())
        }
        _ => write_response(&mut stream, "404 Not Found", "text/plain", b"Not Found"),
    }
}

fn serve_audio_file(stream: &mut TcpStream, path: &Path, range: Option<&str>) -> std::io::Result<()> {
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
        let start = start_s.parse::<u64>().unwrap_or(0).min(len.saturating_sub(1));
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

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) -> std::io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes())?;
    stream.write_all(body)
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

const REMOTE_HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1">
<title>Lokal Phone Remote</title>
<style>
  :root{--bg:#0a0a0a;--s:#141418;--s2:#1d1d24;--b:#2c2c34;--t:#f0f0f2;--m:#8c8c98;--a:#e8ff57}
  *{box-sizing:border-box;font-family:-apple-system,BlinkMacSystemFont,Inter,Segoe UI,sans-serif}
  body{margin:0;background:var(--bg);color:var(--t);padding:18px;max-width:480px;margin-inline:auto}
  .card{background:var(--s);border:1px solid var(--b);border-radius:20px;padding:18px;margin-bottom:16px}
  .art{width:100%;aspect-ratio:1;border-radius:14px;background:linear-gradient(135deg,#2a214a,#141418);object-fit:cover;display:block;margin-bottom:14px}
  h1{font-size:20px;margin:0 0 4px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
  .sub{color:var(--m);font-size:13px;margin:0 0 10px}
  .pill{display:inline-block;padding:3px 9px;border-radius:999px;background:#e8ff5722;color:var(--a);font-size:10px;font-weight:700;margin-bottom:12px}
  .row{display:flex;align-items:center;justify-content:center;gap:18px;margin:14px 0}
  button{background:var(--s2);color:var(--t);border:1px solid var(--b);border-radius:999px;width:46px;height:46px;font-size:18px;cursor:pointer}
  button.play{background:var(--a);color:#0a0a0a;width:60px;height:60px;font-size:22px;font-weight:700;border:none}
  button.on{border-color:var(--a);color:var(--a)}
  input[type=range]{width:100%;accent-color:var(--a)}
  .times{display:flex;justify-content:space-between;font-size:11px;color:var(--m);margin-top:4px}
  .search{width:100%;padding:11px 14px;border-radius:999px;border:1px solid var(--b);background:var(--s2);color:var(--t);font-size:14px;outline:none;margin-bottom:10px}
  .tr{display:flex;justify-content:space-between;align-items:center;padding:10px;border-radius:12px;background:var(--s2);margin-bottom:6px;cursor:pointer}
  .tr small{color:var(--m);display:block;font-size:11px}
</style>
</head>
<body>
  <div class="card">
    <img id="art" class="art" src="/api/artwork" onerror="this.style.opacity=.2">
    <div id="qual" class="pill">LOKAL RUST REMOTE</div>
    <h1 id="title">Connecting…</h1>
    <div id="artist" class="sub">Lokal Desktop</div>
    <input id="seek" type="range" min="0" max="100" value="0" onchange="cmd({cmd:'seek',secs:this.value*dur/100})">
    <div class="times"><span id="pos">0:00</span><span id="dur">0:00</span></div>
    <div class="row">
      <button id="shuf" onclick="cmd({cmd:'toggle_shuffle'})">⇄</button>
      <button onclick="cmd({cmd:'previous'})">⏮</button>
      <button id="play" class="play" onclick="cmd({cmd:'toggle'})">▶</button>
      <button onclick="cmd({cmd:'next'})">⏭</button>
      <button id="rep" onclick="cmd({cmd:'cycle_repeat'})">↻</button>
    </div>
    <div style="display:flex;align-items:center;gap:10px;margin-top:8px">
      <span style="font-size:14px">🔊</span>
      <input id="vol" type="range" min="0" max="100" value="85" oninput="cmd({cmd:'volume',volume:this.value/100})">
    </div>
  </div>
  <div class="card">
    <input class="search" id="q" placeholder="Search desktop library…" oninput="loadLib()">
    <div id="lib"></div>
  </div>
<script>
let dur=0,lastTrack='';
const fmt=s=>{s=Math.max(0,Math.floor(s||0));return Math.floor(s/60)+':'+String(s%60).padStart(2,'0')};
async function cmd(body){await fetch('/api/command',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});setTimeout(poll,120);}
async function poll(){
  try{
    const s=await (await fetch('/api/state')).json();
    dur=s.duration_secs||0;
    document.getElementById('title').textContent=s.title||'Ready to Play';
    document.getElementById('artist').textContent=(s.artist||'Lokal Desktop')+(s.album?' · '+s.album:'');
    document.getElementById('qual').textContent=s.is_live?'● LIVE RADIO':(s.quality||'LOKAL RUST');
    document.getElementById('play').textContent=s.playing?'❚❚':'▶';
    document.getElementById('pos').textContent=fmt(s.position_secs);
    document.getElementById('dur').textContent=s.is_live?'LIVE':fmt(dur);
    if(dur>0)document.getElementById('seek').value=Math.min(100,(s.position_secs/dur)*100);
    document.getElementById('vol').value=Math.round((s.volume||0)*100);
    document.getElementById('shuf').classList.toggle('on',!!s.shuffle);
    document.getElementById('rep').classList.toggle('on',s.repeat&&s.repeat!=='off');
    if(s.track_id!==lastTrack){lastTrack=s.track_id||'';const a=document.getElementById('art');a.style.opacity=1;a.src='/api/artwork?t='+Date.now();}
  }catch{}
}
async function loadLib(){
  const q=encodeURIComponent(document.getElementById('q').value||'');
  const rows=await (await fetch('/api/library?q='+q)).json();
  document.getElementById('lib').innerHTML=rows.slice(0,25).map(t=>`<div class="tr" onclick="cmd({cmd:'play_track',index:${t.index}})"><div><strong>${t.title}</strong><small>${t.artist} · ${t.album}</small></div><small>${t.quality}</small></div>`).join('');
}
poll();loadLib();setInterval(poll,1000);
</script>
</body>
</html>"#;
