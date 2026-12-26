# Lokal Rust 2.0.0 — Native Rust + GPUI Desktop

Native Rust rewrite of Lokal Desktop built on a **zero-UI shared audio & library core (`lokal-core`)** and a **GPU-accelerated GPUI 0.3 interface (`lokal-ui`)** — zero Electron, zero Chromium, zero Node.js runtime overhead.

## What's New in 2.0.0

- **Visual & Typography Parity with Electron 22.0.0:**
  - Bundled **Cal Sans Variable Full** font (`CalSansVF.ttf`) across main chrome and fullscreen player, 10 exact Electron themes + 13 accent swatch overrides, smooth interpolated dominant-color backdrop, marquee titles, clickable multi-artist credits (preserving protected names like `Tyler, the Creator`, `AC/DC`, `Earth, Wind & Fire`), and Like-burst particle dots.
  - Interactive iTunes-7 style **3D Cover Flow** (depth-sorted perspective quads, reflections, drag+coast physics, mouse wheel, flip-sleeve back), **Flow Mood Engine** (breathing Flow Orb, 7 moods, tuner presets, genre boost/exclude chips, Save as Playlist), and **Parent-Genre Taxonomy** with chromatic gradient cards.
  - **Waveform Seekbar** powered by Symphonia 0.6 peak extraction persisted in SQLite `track_waveforms`, plus **AutoEQ 466+ Headphone Profiles** with real-time RBJ biquad parametric EQ and live frequency-response curve.
- **Apple Music-Style Lyrics & 7 GPU Visualizer Modes:**
  - **8 lyrics providers** (`Auto`, `BiniLyrics`, `BetterLyrics`, `LyricsPlus`, `Unison`, `Kugou`, `LRCLIB`, `lyrics.ovh`) + **Lokal Private JSON v1** parser, per-word lift & sweep, indented ad-libs/background vocals, and **120Hz spring-coupled 3-droplet break dots** (`>= 4s` breaks & outro).
  - **7 fullscreen GPU visualizers** (`V` key): **Spectrum**, **Waves**, **Anomaly**, **Lightning**, **MilkDrop**, **Orbital**, and **Prism LED**.
- **Fullscreen Player, Motion Art & Music Video:**
  - **3000ms idle chrome auto-hide**, vertical glassy scroll **VolumePill**, **Cover + Apple Lyrics Split Mode**, and persisted `auto_show_fullscreen_lyrics` / `fullscreen_track_details`.
  - Batched 5-edition **Spotify Canvas** resolver (`spclient` protobuf + Pathfinder fallback, cached in `motion_art_cache` with per-track disable toggle) and **Official Music Video Matcher** (blocklist + Vevo/official/duration scoring).
- **Discovery, Catalogue, Morneye Addons & Extended Sources:**
  - Persistent **Home → Discovery** feeds for **ListenBrainz**, **Last.fm**, **Spotify** (`sp_dc`), and **YouTube Music** cached inside SQLite `discovery_cache` with manual refresh and clear inline setup prompts.
  - **Online Artist & Album Catalogue** (Apple Music / iTunes / Deezer visuals, multi-artist & single-to-parent-album scoring, Follow/Unfollow toggle, Albums vs Singles/EPs filter).
  - **Morneye `.sflx` QuickJS Sandbox** (`rquickjs 0.14` with synchronous `host()` bridge + timeout enforcement) and pure-Rust **AES-128/192/256 CBC/CTR, AES-256-GCM, and Blowfish CBC/CTR** host crypto.
  - **Soulseek (`slskd`)**, **Kouzu (lossless FLAC)**, and **Monochrome** tabs on **Online & Downloads**, plus **Library Folders Browser**, **Ctrl/Shift Multi-Select `SelectionBar`**, **3 Library Media Pre-Scanners** (Lyrics, Canvases, Music Videos), **Recap Story Card + Share Export**, and **SQLite Database Snapshot/Restore/Prune**.

> **Audio Path Transparency:** Playback decodes natively through Symphonia 0.6 and outputs via CPAL 0.18 with optional 10-band EQ, 466-profile AutoEQ parametric EQ, ReplayGain, and soft-limited Volume Booster. OS-mixed, resampled, gain-scaled, or DSP-processed output is never labeled as bit-perfect.

## Highlights from 1.1.0

- **Lokal Link v2 — Morneye-Style Multi-Device Remote & Seamless Handoff:**
  - Pure-Rust LAN server (`:47831`) with **UDP LAN Discovery Beacon (`:47832`)**, **real-time Server-Sent Events (`/api/events`)** for 60fps interpolated scrubbing, and optional **6-digit Pairing PIN** (`X-Lokal-Pin` / `?pin=`).
  - Completely reworked **Mobile Web Remote PWA** with crossfading blurred artwork backdrop, **Now Playing / Synced Lyrics / Up Next / Library** tabs, and a **Devices Bottom Sheet** for 1-tap **Hand Off to This Phone** & **Hand Back to Desktop**, remote Desktop audio output switching, and UPnP/DLNA casting.
  - Top-bar **Devices / Link Popover** with 1-tap toggle, Copy URL, PIN display, and live connected devices list.
- **Full 7-Tab Settings Parity & Cross-Category Search:**
  - Live search bar across all 7 categories (**Appearance**, **Audio & Playback**, **Library & Downloads**, **Link & Remote**, **Addons**, **Integrations**, **Data & About**).
  - **10 Built-In Themes** (`Dark`, `OLED`, `Midnight`, `Warm`, `Light`, `Ocean`, `Forest`, `Cyberpunk`, `Rose Gold`, `Deep Contrast`) + **8 Accent Color Swatch Overrides**, Dynamic Artwork Backdrop toggle, Compact Density, and opt-in telemetry chip.
  - **Duplicate Track Finder**, **Batch Lyrics Indexer**, custom Download Folder, Minimum Track Length filter, Export Listening History JSON, and Settings Backup JSON.
- **Audio, Queue & UX Polish:**
  - **ReplayGain normalization** (reads track/album tags via `lofty`), **Volume Booster up to 150%** with gentle C1-continuous `tanh` soft-clip limiter, persisted startup output device, and **Refresh Output Devices** button.
  - **Drag-to-scrub** seek, volume, and 10-band EQ sliders + scroll-wheel volume adjustment.
  - **Auto-scrolling synced lyrics** with persisted timing offset (`-250ms / 0ms / +250ms`) and Clear Lyrics Cache.
  - **Right-click Track Context Menu** (Play, Play Next, Add to Queue, Like, Edit Tags for ANY track, Go to Album/Artist, Reveal Folder, Delete with confirm), Playlist Delete confirmation, Queue Move Up/Down & Save Queue as Playlist, Sleep Timer (`15m–60m`) with live countdown, and persistent concurrent downloads with Retry/Remove/Clear Completed.
  - Cached artwork existence checks (zero per-frame `stat()` syscalls) and background-threaded UPnP casting.

## Feature Parity Highlights

- **Zero-Migration `lokal.db` Compatibility:** Automatically opens your existing Electron Lokal SQLite database in WAL mode (tracks, likes, play counts, play history, playlists, cached lyrics, settings) or initializes a fresh compatible DB.
- **Native Rust Audio Engine:** Symphonia 0.6 + CPAL 0.18 + lock-free SPSC ring buffer supporting FLAC, WAV, ALAC, MP3, AAC/M4A, OGG, Opus, AIFF, live HTTP Internet Radio streams, playback speed (`0.5×–2.0×`), crossfade envelopes, ReplayGain, soft-limited 150% Volume Booster, hot-swappable output devices, and honest live signal-path telemetry.
- **10-Band Biquad EQ & 4-Mode GPU Visualizers:** Interactive 10-band graphic EQ (`31 Hz–16 kHz`, 6 presets, true bypass) + 32-band Hann-windowed FFT spectrum driving **4 fullscreen GPU visualizer modes** (`V` key: **Spectrum**, **Mirrored Waves**, **Orbital Pulse**, **Prism LED Matrix**).
- **Online Search, Eclipse/Lokal Addons & `yt-dlp` Downloader:** Install Eclipse Music / Lokal protocol addons (`/manifest.json`, `/search`, `/stream`) in Settings → Addons, search YouTube / SoundCloud / Addons in one place, stream natively, or paste any URL for concurrent downloads into your library (Original / FLAC / MP3 / Opus / M4A) with Retry & automatic re-indexing.
- **Pure-Rust Spectral Fake-FLAC Detector:** Analyzes high-frequency cutoffs (`15–21 kHz` vs `1–8 kHz`) using Symphonia + FFT with **zero `ffmpeg` dependency**, persisting verdicts directly to `lokal.db`.
- **Multi-Provider Word-Synced Lyrics:** Local sidecar `.ttml`/`.lrc`, embedded file tags, SQLite cache, plus live BetterLyrics (TTML word-sync), LyricsPlus, LRCLIB, lyrics.ovh, and manual `.lrc`/`.ttml` import.
- **Listening Recap & History:** Week / Month / Year / All-Time stats, 24-hour listening clock, Top Artists, Top Tracks, Top Albums, and Top Genres computed from `play_history`.
- **Library, Albums, Artists, Genres & Smart Playlists:** Virtualized list for 50k+ tracks, parallel `jwalk + rayon + lofty` folder scanning, live `notify` folder watcher, inline on-disk audio tag editor, built-in Smart Playlists, and M3U/M3U8 import & export.
- **Internet Radio, Discord RPC & ListenBrainz:** Live Radio Browser directory with favorites and native Rust streaming; opt-in pure-Rust Discord Rich Presence IPC (`Listening to ...` + Hide When Paused) and ListenBrainz scrobbling; native OS media keys (MPRIS2 / macOS Now Playing).

## Keyboard Shortcuts

| Key | Action |
|---|---|
| `Space` | Play / Pause |
| `/` or `Ctrl/Cmd + K` | Focus Search |
| `Ctrl/Cmd + ,` | Open Settings |
| `Ctrl/Cmd + A` | Select All in Active Text Input |
| `Left` / `Right` | Seek −5s / +5s |
| `Shift + Left` / `Right` | Previous / Next Track |
| `Up` / `Down` | Volume ±5% (or scroll wheel over volume slider) |
| `M` | Mute |
| `F` | Toggle Fullscreen Player |
| `L` | Toggle Fullscreen Word-Synced Lyrics |
| `V` | Toggle Fullscreen Live FFT Visualizer |
| `I` | Toggle Right Inspector (`Details / Lyrics / Queue`) |
| `S` / `R` | Toggle Shuffle / Cycle Repeat |
| `Esc` | Close Fullscreen / Dismiss Overlays |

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

## Install Lokal Rust Preview Builds

- **Windows installer:** Run `Lokal-Rust-<version>-windows-x64-setup.exe`. It installs per-user to `%LOCALAPPDATA%\Programs\Lokal Rust`, creates a Start Menu shortcut, and registers an uninstall entry. It does not require administrator access or replace the Electron app.
- **Windows portable:** Extract `Lokal-Rust-<version>-windows-x64.zip` and run `Lokal-Rust.exe`. This is a portable app, not an installer.
- **macOS:** Extract the platform ZIP and move `Lokal Rust.app` to `/Applications`. The preview is ad-hoc signed and not notarized.
- **Linux:** Extract the platform tarball and run `./lokal-rust`. The preview currently ships as a portable archive, not a system package.

## Release & Electron Transition Strategy

1. **Phase 1 — Side-by-Side Preview (`Lokal Rust 2.0.0` on tag `rust`):**
   - Published on GitHub Releases under the rolling tag `rust` (`prerelease: true`, `make_latest: false`) alongside the stable Electron release (`Desktop — 22.0.0`, tag `desktop`).
   - Includes a per-user Windows NSIS installer and portable ZIP; the macOS app bundle and Linux tarball remain portable archives.
   - Contains **no** `latest*.yml` updater manifests, so existing Electron installs and `electron-updater` stay 100% untouched while testers try `Lokal Rust 2.0.0` with their existing `lokal.db` and submit feedback.
   - `scripts/desktop_releases.py` explicitly preserves the `rust` tag and release during Electron release cleanup.
   - Trigger publication anytime via `.github/workflows/rust-alpha.yml` (`workflow_dispatch` with `publish_release: true`, or pushing a `rust-v*` tag such as `rust-v2.0.0`).
2. **Phase 2 — Seamless Electron → Rust Cutover (Future `desktop` release):**
   - Once community testing and parity sign-off are complete, package the native Rust binary into the standard platform installers (`.exe` NSIS, `.dmg` + `-mac.zip`, `.AppImage` + `.deb`) with matching `latest*.yml` manifests at a version newer than Electron (`23.0.0+`) on the `desktop` rolling tag.
   - Existing Electron installations automatically download and replace Electron with the native Rust app through the built-in updater, preserving `lokal.db` without migration.
