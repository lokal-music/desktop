# Lokal v2 — Native Rust + GPUI Alpha

Experimental native rewrite of Lokal Desktop built on a **shared Rust audio/library core (`lokal-core`)** and a **GPU-accelerated GPUI 0.3 desktop interface (`lokal-ui`)** — zero Electron, zero Chromium, zero Node.js runtime overhead.

## Architecture

```text
native/
├── crates/
│   ├── lokal-core/   # Zero-UI reusable Rust core
│   │   ├── audio.rs      # Symphonia 0.6 + CPAL 0.18 + lock-free ringbuf playback engine
│   │   ├── dsp.rs        # 10-band biquad peaking EQ + 32-band Hann FFT spectrum analyzer
│   │   ├── db.rs         # SQLite WAL layer directly compatible with existing Electron lokal.db
│   │   ├── scanner.rs    # Parallel jwalk + rayon + lofty scanner & quality tier classifier
│   │   ├── artwork.rs    # SIMD fast_image_resize thumbnail pipeline + dominant color extraction
│   │   ├── lyrics.rs     # Sidecar .lrc / Enhanced LRC / .ttml + SQLite cache + LRCLIB lookup
│   │   ├── library.rs    # Sub-ms multi-term search, albums, artists, auto-generated mixes
│   │   ├── queue.rs      # Fisher-Yates shuffle, Repeat Off/All/One, Up Next queue
│   │   ├── media_keys.rs # Native OS media controls (MPRIS2 / macOS Now Playing)
│   │   └── telemetry.rs  # Live startup waterfall & process RSS memory telemetry
│   └── lokal-ui/     # Native GPUI 0.3 frontend (Metal / DirectX / Vulkan)
│       ├── main.rs       # Pre-window DB warm load + embedded font registration
│       ├── app.rs        # Reactive state, adaptive ticker, shortcuts, 24-bit demo synth
│       ├── pages.rs      # Home, virtualized uniform_list Library, Albums, Artists, Quality, EQ
│       ├── views.rs      # Top bar, Sidebar, artwork-tinted Inspector, Player Bar, Fullscreen
│       ├── widgets.rs    # 2x2 mix collages, quality pills, live FFT bars, interactive sliders
│       └── theme.rs      # Lokal Dark, OLED, Midnight, Warm, and Light themes
```

## Existing Library Compatibility

On launch, `lokal` automatically checks your standard Lokal Desktop data directory for an existing `lokal.db` (or `LOKAL_DATA_DIR` if set) and opens it safely in SQLite WAL mode — so your existing tracks, likes, play counts, playlists, and cached lyrics appear immediately without touching your Electron install.

If you launch on a clean machine, click **Select Music Folder** or **Play 24-bit Demo Track + Synced Lyrics** to audition the native audio engine, 10-band EQ, live FFT spectrum, and word-synced lyrics immediately.

## Keyboard Shortcuts

| Key | Action |
|---|---|
| `Space` | Play / Pause |
| `/` or `Ctrl/Cmd + K` | Focus Search |
| `Left` / `Right` | Seek −5s / +5s |
| `Shift + Left` / `Right` | Previous / Next Track |
| `Up` / `Down` | Volume ±5% |
| `M` | Mute |
| `F` | Toggle Fullscreen Player |
| `L` | Toggle Fullscreen Synced Lyrics |
| `I` | Toggle Right Inspector (`Details / Lyrics / Queue`) |
| `S` / `R` | Toggle Shuffle / Cycle Repeat |
| `Esc` | Close Fullscreen / Unfocus Search |

## Build & Run

```bash
cd native
cargo test --workspace
cargo run --release --bin lokal
```

### Linux Build Prerequisites (Ubuntu / Debian)
```bash
sudo apt-get install -y libasound2-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libwayland-dev libvulkan-dev \
  libgtk-3-dev libdbus-1-dev
```
