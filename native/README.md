# Lokal Rust 1.0.1 — Native Rust + GPUI Desktop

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

## Release & Electron Transition Strategy

1. **Phase 1 — Side-by-Side Preview (`Lokal Rust 1.0.0` on tag `rust`):**
   - Published on GitHub Releases under the rolling tag `rust` (`prerelease: true`, `make_latest: false`) alongside the stable Electron release (`Desktop — 22.0.0`, tag `desktop`).
   - Contains **no** `latest*.yml` updater manifests, so existing Electron installs and `electron-updater` stay 100% untouched while testers try `Lokal Rust 1.0.0` with their existing `lokal.db` and submit feedback.
   - `scripts/desktop_releases.py` explicitly preserves the `rust` tag and release during Electron release cleanup.
   - Trigger publication anytime via `.github/workflows/rust-alpha.yml` (`workflow_dispatch` with `publish_release: true`, or pushing a `rust-v*` tag such as `rust-v1.0.0`).
2. **Phase 2 — Seamless Electron → Rust Cutover (Future `desktop` release):**
   - Once community testing and parity sign-off are complete, package the native Rust binary into the standard platform installers (`.exe` NSIS, `.dmg` + `-mac.zip`, `.AppImage` + `.deb`) with matching `latest*.yml` manifests at a version newer than Electron (`23.0.0+`) on the `desktop` rolling tag.
   - Existing Electron installations automatically download and replace Electron with the native Rust app through the built-in updater, preserving `lokal.db` without migration.

