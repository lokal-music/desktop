//! Real Electron Butterchurn MilkDrop WebGL2 host (via Windows WebView2 off-screen STA window).
//!
//! Runs the exact MIT-licensed `butterchurn.min.js` + `butterchurnPresetsMinimal.min.js`
//! extracted from Electron's bundle, filtered with the identical `TOO_HEAVY` + `EXCLUDED_PRESETS`
//! rules from `src/visualizers/milkDropPresets.mjs`.
//!
//! Zero HWND airspace issues: renders into a 320×180 WebGL2 canvas, synchronously reads back
//! `gl.readPixels` RGBA, converts to top-down BGRA `Arc<RenderImage>`, and feeds GPUI directly.
//! Sleeps cleanly (~0% CPU/GPU) via `/poll` when hidden or paused.

use crate::milkdrop::{MILK_H, MILK_W};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use lokal_core::dsp::BUTTERCHURN_WAVEFORM_SAMPLES;
use parking_lot::Mutex;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[cfg(windows)]
const BUTTERCHURN_JS: &[u8] = include_bytes!("../assets/butterchurn/butterchurn.min.js");
#[cfg(windows)]
const PRESETS_JS: &[u8] = include_bytes!("../assets/butterchurn/butterchurnPresetsMinimal.min.js");

const FRAME_RGBA_BYTES: usize = MILK_W * MILK_H * 4;
const CTRL_HDR_BYTES: usize = 12;

#[cfg(windows)]
const HOST_HTML: &str = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><style>html,body{margin:0;padding:0;overflow:hidden;background:#000}</style></head>
<body>
<canvas id="c" width="320" height="180"></canvas>
<script src="/butterchurn.min.js"></script>
<script src="/presets.min.js"></script>
<script>
(() => {
  const W = 320, H = 180;
  const TOO_HEAVY = /mandelbox|reaction diffusion/i;
  const EXCLUDED = new Set(['idiot - star of annon']);
  const norm = n => String(n || '').trim().toLowerCase().replace(/\s*-\s*/g, ' - ').replace(/\s+/g, ' ');
  const unwrap = (mod, key) => [mod, mod && mod.default, mod && mod.default && mod.default.default].find(v => v && typeof v[key] === 'function');

  const bc = unwrap(window.butterchurn, 'createVisualizer');
  const pack = unwrap(window.butterchurnPresetsMinimal, 'getPresets');
  if (!bc || !pack) {
    fetch('/status', { method: 'POST', body: 'error:missing_globals' }).catch(() => {});
    return;
  }

  const allPresets = pack.getPresets();
  const names = Object.keys(allPresets).filter(n => !TOO_HEAVY.test(n) && !EXCLUDED.has(norm(n)));
  if (!names.length) {
    fetch('/status', { method: 'POST', body: 'error:no_presets' }).catch(() => {});
    return;
  }

  const canvas = document.getElementById('c');
  canvas.width = W;
  canvas.height = H;
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, depth: true, stencil: false, preserveDrawingBuffer: false });
  if (!gl) {
    fetch('/status', { method: 'POST', body: 'error:no_webgl2' }).catch(() => {});
    return;
  }

  const viz = bc.createVisualizer(null, canvas, {
    width: W,
    height: H,
    pixelRatio: 1,
    textureRatio: 1,
    meshWidth: 32,
    meshHeight: 24,
  });

  const pixels = new Uint8Array(W * H * 4);
  const wave = new Uint8Array(1024);
  wave.fill(128);
  let currentIdx = Math.floor(Math.random() * names.length);
  let lastCmdSeq = 0;

  try { viz.loadPreset(allPresets[names[currentIdx]], 0); } catch (e) {}

  fetch('/presets', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ names, initialIdx: currentIdx }),
  }).catch(() => {});

  function parseCtrl(buf) {
    const u8 = new Uint8Array(buf);
    if (u8.length < 12) return { active: 0, cmdSeq: 0, presetIdx: currentIdx, blendMs: 1000 };
    const dv = new DataView(buf);
    const active = u8[0];
    const cmdSeq = dv.getUint32(1, true);
    const presetIdx = dv.getUint32(5, true);
    const blendMs = dv.getUint16(9, true);
    if (u8.length >= 12 + 1024) {
      wave.set(u8.subarray(12, 12 + 1024));
    }
    if (cmdSeq !== lastCmdSeq) {
      lastCmdSeq = cmdSeq;
      currentIdx = ((presetIdx % names.length) + names.length) % names.length;
      try { viz.loadPreset(allPresets[names[currentIdx]], blendMs / 1000.0); } catch (e) {}
    }
    return { active };
  }

  async function loop() {
    let active = 0;
    try {
      const pr = await fetch('/poll', { cache: 'no-store' });
      active = parseCtrl(await pr.arrayBuffer()).active;
    } catch (e) {
      setTimeout(loop, 200);
      return;
    }
    if (!active) {
      setTimeout(loop, 140);
      return;
    }
    const t0 = performance.now();
    try {
      viz.render({
        audioLevels: {
          timeByteArray: wave,
          timeByteArrayL: wave,
          timeByteArrayR: wave,
        },
        elapsedTime: 1 / 30,
      });
      gl.readPixels(0, 0, W, H, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
      const fr = await fetch('/frame', {
        method: 'POST',
        headers: { 'Content-Type': 'application/octet-stream' },
        body: pixels,
      });
      parseCtrl(await fr.arrayBuffer());
    } catch (e) {
      setTimeout(loop, 200);
      return;
    }
    const elapsed = performance.now() - t0;
    const wait = Math.max(0, 33.3 - elapsed);
    setTimeout(loop, wait);
  }

  loop();
})();
</script>
</body>
</html>
"#;

pub struct SharedHostState {
    pub active: AtomicBool,
    pub stop: AtomicBool,
    pub ready: AtomicBool,
    pub failed: AtomicBool,
    pub cmd_seq: AtomicU32,
    pub target_preset_idx: AtomicU32,
    pub blend_ms: AtomicU32,
    pub rev: AtomicU64,
    pub preset_names: Mutex<Vec<String>>,
    pub waveform: Mutex<[u8; BUTTERCHURN_WAVEFORM_SAMPLES]>,
    pub latest_image: Mutex<Option<Arc<RenderImage>>>,
    pub pending_drops: Mutex<Vec<Arc<RenderImage>>>,
    pub last_active_at: Mutex<Instant>,
}

impl SharedHostState {
    fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            cmd_seq: AtomicU32::new(0),
            target_preset_idx: AtomicU32::new(0),
            blend_ms: AtomicU32::new(1000),
            rev: AtomicU64::new(0),
            preset_names: Mutex::new(Vec::new()),
            waveform: Mutex::new([128; BUTTERCHURN_WAVEFORM_SAMPLES]),
            latest_image: Mutex::new(None),
            pending_drops: Mutex::new(Vec::new()),
            last_active_at: Mutex::new(Instant::now()),
        }
    }

    fn ctrl_packet(&self) -> Vec<u8> {
        // Auto-pause if UI stopped polling for > 600ms (hidden/closed)
        let active = self.active.load(Ordering::Acquire)
            && self.last_active_at.lock().elapsed() < Duration::from_millis(600);
        let mut buf = vec![0u8; CTRL_HDR_BYTES + BUTTERCHURN_WAVEFORM_SAMPLES];
        buf[0] = if active { 1 } else { 0 };
        buf[1..5].copy_from_slice(&self.cmd_seq.load(Ordering::Acquire).to_le_bytes());
        buf[5..9].copy_from_slice(&self.target_preset_idx.load(Ordering::Acquire).to_le_bytes());
        let blend = self.blend_ms.load(Ordering::Acquire).min(u16::MAX as u32) as u16;
        buf[9..11].copy_from_slice(&blend.to_le_bytes());
        buf[11] = 0;
        let wf = *self.waveform.lock();
        buf[CTRL_HDR_BYTES..].copy_from_slice(&wf);
        buf
    }
}

pub struct ButterchurnHost {
    shared: Arc<SharedHostState>,
    _server_thread: JoinHandle<()>,
    _webview_thread: JoinHandle<()>,
}

impl ButterchurnHost {
    pub fn try_spawn() -> Option<Self> {
        #[cfg(not(windows))]
        {
            None
        }
        #[cfg(windows)]
        {
            let listener = TcpListener::bind("127.0.0.1:0").ok()?;
            listener.set_nonblocking(true).ok()?;
            let port = listener.local_addr().ok()?.port();
            let shared = Arc::new(SharedHostState::new());

            let shared_srv = Arc::clone(&shared);
            let server_thread = std::thread::Builder::new()
                .name("butterchurn-http".into())
                .spawn(move || run_http_server(listener, shared_srv))
                .ok()?;

            let shared_wv = Arc::clone(&shared);
            let webview_thread = std::thread::Builder::new()
                .name("butterchurn-webview2".into())
                .spawn(move || {
                    if let Err(err) = run_webview2_host(port, shared_wv.clone()) {
                        tracing::warn!("Butterchurn WebView2 host unavailable: {err}");
                        shared_wv.failed.store(true, Ordering::Release);
                    }
                })
                .ok()?;

            Some(Self {
                shared,
                _server_thread: server_thread,
                _webview_thread: webview_thread,
            })
        }
    }

    pub fn is_ready(&self) -> bool {
        self.shared.ready.load(Ordering::Acquire)
    }

    pub fn is_failed(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }

    pub fn rev(&self) -> u64 {
        self.shared.rev.load(Ordering::Acquire)
    }

    pub fn update_waveform(&self, wf: &[u8; BUTTERCHURN_WAVEFORM_SAMPLES], active: bool) {
        *self.shared.waveform.lock() = *wf;
        *self.shared.last_active_at.lock() = Instant::now();
        self.shared.active.store(active, Ordering::Release);
    }

    pub fn preset_names(&self) -> Vec<String> {
        self.shared.preset_names.lock().clone()
    }

    pub fn preset_count(&self) -> usize {
        self.shared.preset_names.lock().len()
    }

    pub fn current_preset_idx(&self) -> usize {
        self.shared.target_preset_idx.load(Ordering::Acquire) as usize
    }

    pub fn set_preset(&self, idx: usize, blend_secs: f32) {
        let len = self.preset_count().max(1);
        let wrapped = (idx % len) as u32;
        self.shared.target_preset_idx.store(wrapped, Ordering::Release);
        self.shared
            .blend_ms
            .store((blend_secs.clamp(0.0, 10.0) * 1000.0) as u32, Ordering::Release);
        self.shared.cmd_seq.fetch_add(1, Ordering::AcqRel);
    }

    pub fn latest_frame(&self) -> Option<Arc<RenderImage>> {
        self.shared.latest_image.lock().clone()
    }

    pub fn take_dropped_images(&self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut *self.shared.pending_drops.lock())
    }
}

impl Drop for ButterchurnHost {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.active.store(false, Ordering::Release);
    }
}

/// Convert bottom-up WebGL RGBA bytes into top-down GPUI BGRA bytes.
pub fn rgba_bottom_up_to_bgra_top_down(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut bgra = vec![0u8; w * h * 4];
    for y in 0..h {
        let src_row = (h - 1 - y) * w * 4;
        let dst_row = y * w * 4;
        for x in 0..w {
            let si = src_row + x * 4;
            let di = dst_row + x * 4;
            bgra[di] = rgba[si + 2];
            bgra[di + 1] = rgba[si + 1];
            bgra[di + 2] = rgba[si];
            bgra[di + 3] = 255;
        }
    }
    bgra
}

#[cfg(windows)]
fn run_http_server(listener: TcpListener, shared: Arc<SharedHostState>) {
    while !shared.stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                handle_http_client(stream, &shared);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(8));
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

#[cfg(windows)]
fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, Vec<u8>)> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 8192];
    let mut header_end = None;
    let mut content_len = 0usize;

    loop {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if header_end.is_none() {
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                let hdr_str = String::from_utf8_lossy(&buf[..pos]);
                for line in hdr_str.lines().skip(1) {
                    if let Some((k, v)) = line.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse::<usize>().unwrap_or(0);
                        }
                    }
                }
            }
        }
        if let Some(he) = header_end {
            if buf.len() >= he + content_len {
                break;
            }
        }
        if buf.len() > 2 * 1024 * 1024 {
            return None;
        }
    }

    let he = header_end?;
    let hdr_str = String::from_utf8_lossy(&buf[..he]);
    let first = hdr_str.lines().next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.split('?').next().unwrap_or("/").to_string();
    let body = buf[he..(he + content_len).min(buf.len())].to_vec();
    Some((method, path, body))
}

#[cfg(windows)]
fn write_http_resp(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(body);
}

#[cfg(windows)]
fn handle_http_client(mut stream: TcpStream, shared: &SharedHostState) {
    let Some((method, path, body)) = read_http_request(&mut stream) else {
        return;
    };
    match (method.as_str(), path.as_str()) {
        ("GET", "/") => write_http_resp(&mut stream, "200 OK", "text/html; charset=utf-8", HOST_HTML.as_bytes()),
        ("GET", "/butterchurn.min.js") => write_http_resp(&mut stream, "200 OK", "application/javascript; charset=utf-8", BUTTERCHURN_JS),
        ("GET", "/presets.min.js") => write_http_resp(&mut stream, "200 OK", "application/javascript; charset=utf-8", PRESETS_JS),
        ("GET", "/poll") => {
            let pkt = shared.ctrl_packet();
            write_http_resp(&mut stream, "200 OK", "application/octet-stream", &pkt);
        }
        ("POST", "/presets") => {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) {
                if let Some(arr) = v.get("names").and_then(|x| x.as_array()) {
                    let names: Vec<String> = arr
                        .iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect();
                    if !names.is_empty() {
                        let init_idx = v
                            .get("initialIdx")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(0) as u32;
                        *shared.preset_names.lock() = names;
                        shared.target_preset_idx.store(init_idx, Ordering::Release);
                    }
                }
            }
            write_http_resp(&mut stream, "200 OK", "text/plain", b"ok");
        }
        ("POST", "/status") => {
            let msg = String::from_utf8_lossy(&body);
            if msg.starts_with("error:") {
                tracing::warn!("Butterchurn JS reported {msg}");
                shared.failed.store(true, Ordering::Release);
            }
            write_http_resp(&mut stream, "200 OK", "text/plain", b"ok");
        }
        ("POST", "/frame") => {
            if body.len() == FRAME_RGBA_BYTES {
                let bgra = rgba_bottom_up_to_bgra_top_down(&body, MILK_W, MILK_H);
                if let Some(img) = RgbaImage::from_raw(MILK_W as u32, MILK_H as u32, bgra) {
                    let render_img = Arc::new(RenderImage::new(vec![Frame::new(img)]));
                    let prev = shared.latest_image.lock().replace(render_img);
                    if let Some(old) = prev {
                        shared.pending_drops.lock().push(old);
                    }
                    shared.ready.store(true, Ordering::Release);
                    shared.rev.fetch_add(1, Ordering::Release);
                }
            }
            let pkt = shared.ctrl_packet();
            write_http_resp(&mut stream, "200 OK", "application/octet-stream", &pkt);
        }
        _ => write_http_resp(&mut stream, "404 Not Found", "text/plain", b"not found"),
    }
}

#[cfg(windows)]
fn run_webview2_host(port: u16, shared: Arc<SharedHostState>) -> anyhow::Result<()> {
    use std::cell::RefCell;
    use std::rc::Rc;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{PCWSTR, w};

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let hinst = GetModuleHandleW(None)?;
        let cls_name = w!("LokalButterchurnHostClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: cls_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls_name,
            w!("LokalButterchurnHost"),
            WS_POPUP,
            -32000,
            -32000,
            MILK_W as i32,
            MILK_H as i32,
            None,
            None,
            Some(hinst.into()),
            None,
        )?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        let data_dir = dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("Lokal-Rust")
            .join("webview2-milkdrop");
        let _ = std::fs::create_dir_all(&data_dir);
        let data_dir_w: Vec<u16> = data_dir
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        let url = format!("http://127.0.0.1:{port}/");
        let url_w: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();

        let controller_slot: Rc<RefCell<Option<ICoreWebView2Controller>>> =
            Rc::new(RefCell::new(None));
        let shared_env = Arc::clone(&shared);
        let controller_env = Rc::clone(&controller_slot);

        let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |res, env: Option<ICoreWebView2Environment>| {
                if res.is_err() || env.is_none() {
                    shared_env.failed.store(true, Ordering::Release);
                    return Ok(());
                }
                let env = env.unwrap();
                let shared_ctrl = Arc::clone(&shared_env);
                let slot = Rc::clone(&controller_env);
                let url_w_inner = url_w.clone();

                let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                    move |res, ctrl: Option<ICoreWebView2Controller>| {
                        if res.is_err() || ctrl.is_none() {
                            shared_ctrl.failed.store(true, Ordering::Release);
                            return Ok(());
                        }
                        let ctrl = ctrl.unwrap();
                        let _ = ctrl.SetBounds(RECT {
                            left: 0,
                            top: 0,
                            right: MILK_W as i32,
                            bottom: MILK_H as i32,
                        });
                        let _ = ctrl.SetIsVisible(true);
                        if let Ok(webview) = ctrl.CoreWebView2() {
                            let _ = webview.Navigate(PCWSTR(url_w_inner.as_ptr()));
                        }
                        *slot.borrow_mut() = Some(ctrl);
                        Ok(())
                    },
                ));
                let _ = env.CreateCoreWebView2Controller(hwnd, &ctrl_handler);
                Ok(())
            },
        ));

        let create_res = CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            PCWSTR(data_dir_w.as_ptr()),
            None,
            &env_handler,
        );
        if create_res.is_err() {
            let _ = DestroyWindow(hwnd);
            CoUninitialize();
            return Err(anyhow::anyhow!("CreateCoreWebView2EnvironmentWithOptions failed"));
        }

        let mut msg = MSG::default();
        while !shared.stop.load(Ordering::Acquire) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    shared.stop.store(true, Ordering::Release);
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(12));
        }

        if let Some(ctrl) = controller_slot.borrow_mut().take() {
            let _ = ctrl.Close();
        }
        let _ = DestroyWindow(hwnd);
        CoUninitialize();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_bottom_up_rgba_to_top_down_bgra() {
        // 2x2 image: bottom row (row 0 in GL) = red (255,0,0,255), green (0,255,0,255)
        // top row (row 1 in GL) = blue (0,0,255,255), white (255,255,255,255)
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 255,
            0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let bgra = rgba_bottom_up_to_bgra_top_down(&rgba, 2, 2);
        // Top-left (GL row 1, col 0 = blue) -> BGRA (255,0,0,255)
        assert_eq!(&bgra[0..4], &[255, 0, 0, 255]);
        // Top-right (GL row 1, col 1 = white) -> BGRA (255,255,255,255)
        assert_eq!(&bgra[4..8], &[255, 255, 255, 255]);
        // Bottom-left (GL row 0, col 0 = red) -> BGRA (0,0,255,255)
        assert_eq!(&bgra[8..12], &[0, 0, 255, 255]);
        // Bottom-right (GL row 0, col 1 = green) -> BGRA (0,255,0,255)
        assert_eq!(&bgra[12..16], &[0, 255, 0, 255]);
    }
}
