# Lokal v2 — Native Rust + GPUI Alpha

Native Rust rewrite of Lokal Desktop built on a **zero-UI shared audio & library core (`lokal-core`)** and a **GPU-accelerated GPUI 0.3 interface (`lokal-ui`)** — zero Electron, zero Chromium, zero Node.js runtime overhead.

## Feature Parity Highlights

- **Zero-Migration `lokal.db` Compatibility:** Automatically opens your existing Electron Lokal SQLite database in WAL mode (tracks, likes, play counts, play history, playlists, cached lyrics, settings) or initializes a fresh compatible DB.
- **Native Rust Audio Engine:** Symphonia 0.6 + CPAL 0.18 + lock-free SPSC ring buffer supporting FLAC, WAV, ALAC, MP3, AAC/M4A, OGG, Opus, AIFF, live HTTP Internet Radio streams, playback speed (`0.5×–2.0×`), track fade/crossfade envelopes, hot-swappable output devices, and honest live signal-path telemetry.
- **10-Band Biquad EQ & 4-Mode GPU Visualizers:** Interactive 10-band graphic EQ (`31 Hz–16 kHz`, 6 presets, true bypass) + 32-band Hann-windowed FFT spectrum driving **4 fullscreen GPU visualizer modes** (`V` key: **Spectrum**, **Mirrored Waves**, **Orbital Pulse**, **Prism LED Matrix**).
- **Online Search, Eclipse/Lokal Addons & `yt-dlp` Downloader:** Install Eclipse Music / Lokal protocol addons (`/manifest.json`, `/search`, `/stream`) in Settings → Addons, search YouTube / SoundCloud / Addons in one place, stream natively, or paste any URL to download directly into your library (Original / FLAC / MP3 / Opus / M4A) with automatic re-indexing.
- **Embedded Phone Remote PWA & UPnP/DLNA Casting:** Opt-in pure-Rust LAN HTTP server (`http://<lan-ip>:47831`) serving a mobile dark-mode remote control web app + SSDP UPnP/DLNA speaker/TV discovery and AVTransport casting.
- **Pure-Rust Spectral Fake-FLAC Detector:** Analyzes high-frequency cutoffs (`15–21 kHz` vs `1–8 kHz`) using Symphonia + FFT with **zero `ffmpeg` dependency**, persisting verdicts directly to `lokal.db`.
- **Multi-Provider Word-Synced Lyrics:** Local sidecar `.ttml`/`.lrc`, embedded file tags, SQLite cache, plus live BetterLyrics (TTML word-sync), LyricsPlus, LRCLIB, lyrics.ovh, and manual `.lrc`/`.ttml` import.
- **Listening Recap & History:** Week / Month / Year / All-Time stats, 24-hour listening clock, Top Artists, Top Tracks, Top Albums, and Top Genres computed from `play_history`.
- **Library, Albums, Artists, Genres & Smart Playlists:** Virtualized `uniform_list` for 50k+ tracks, parallel `jwalk + rayon + lofty` folder scanning, live `notify` folder watcher, inline on-disk audio tag editor, built-in Smart Playlists, and M3U/M3U8 import & export.
- **Internet Radio, Discord RPC & ListenBrainz:** Live Radio Browser directory with favorites and native Rust streaming; opt-in pure-Rust Discord Rich Presence IPC (`Listening to ...`) and ListenBrainz scrobbling; native OS media keys (MPRIS2 / macOS Now Playing).
- **5 Built-In Lokal Themes & Persistent Settings:** Dark (`#0a0a0a` + `#e8ff57`), OLED, Midnight, Warm, and Light, all saved automatically in `lokal.db`.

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
| `L` | Toggle Fullscreen Word-Synced Lyrics |
| `V` | Toggle Fullscreen Live FFT Visualizer |
| `I` | Toggle Right Inspector (`Details / Lyrics / Queue`) |
| `S` / `R` | Toggle Shuffle / Cycle Repeat |
| `Esc` | Close Fullscreen / Cancel Edit |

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
