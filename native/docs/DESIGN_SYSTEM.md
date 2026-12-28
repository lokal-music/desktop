# Lokal Desktop Design System

Unified specification synthesized from six professional design systems, applied consistently across the Rust/GPUI desktop app (`crates/lokal-ui`).

## Sources & Responsibilities

| System | Role in Lokal |
| --- | --- |
| **Apple HIG** *(base)* | Clarity, deference (borderless dark canvas), desktop typography hierarchy, comfortable hit targets, WCAG 2.1 AA legibility |
| **Microsoft Fluent 2** | `4px` base spacing grid, restrained corner radii, subtle hairline elevation over heavy borders |
| **Atlassian Design System** | `8px` spatial rhythm & generous breathing room between content groups |
| **IBM Carbon** | Strict spacing tokens (zero arbitrary pixel drift) & solid alignment grids |
| **Google Material 3** | Adaptive window size classes (`Compact`, `Medium`, `Expanded`) responding smoothly to resize and inspector state |
| **Ant Design** | `24`-column dashboard proportions (`10/14` Expanded, `12/12` Medium, `24` Compact; Settings `768px = 24 × 32px`) |

---

## 1. Spacing Scale (Strict 4px / 8px — Zero Mixed Scales)

Implemented in [`design_tokens.rs`](../crates/lokal-ui/src/design_tokens.rs).

| Token | Value | Use |
| --- | --- | --- |
| `SPACE_0` | `0px` | Reset / flush edge |
| `SPACE_05` | `2px` | Hairline micro-stacking inside a single metadata cell only |
| `SPACE_1` | `4px` | Tight icon-to-text gap, compact chip vertical padding |
| `SPACE_2` | `8px` | Standard inline gap, row vertical padding, compact margins |
| `SPACE_3` | `12px` | Card/panel inner padding (compact), list row horizontal padding, grid gutter (Compact) |
| `SPACE_4` | `16px` | Standard panel padding, grid gutter (Medium/Expanded), page padding (Compact) |
| `SPACE_6` | `24px` | Section gap, page padding (Medium/Expanded) |
| `SPACE_8` | `32px` | Generous page horizontal padding (Expanded) |
| `SPACE_12` | `48px` | Hero / empty-state vertical breathing room |
| `FLOATING_BAR_CLEARANCE` | `104px` | Bottom scroll padding clearing floating glass player bar (`80 + 12 + 12`) |
| `LYRICS_SIDE_CLEARANCE` | `112px` | Right-sidebar synced lyrics scroll clearance |
| `LYRICS_FS_CLEARANCE` | `144px` | Fullscreen synced lyrics scroll clearance |

## 2. Typography Scale (7 Apple HIG Desktop Roles + 2 Lyrics Roles)

| Token | Size | Role |
| --- | --- | --- |
| `TEXT_CAPTION` | `11px` | Eyebrows, table headers, timestamps, badges, secondary labels |
| `TEXT_FOOTNOTE` | `12px` | Track artist/album subtitles, helper descriptions, buttons |
| `TEXT_BODY` | `13px` | Primary track titles, nav labels, form controls, standard prose |
| `TEXT_CALLOUT` | `15px` | Emphasized subheaders, modal titles, fullscreen artist |
| `TEXT_TITLE_3` | `18px` | Settings/Quality section headers, hero track title |
| `TEXT_TITLE_2` | `24px` | Page titles (`ALBUMS`, `ARTISTS`, `Your listening eras`) |
| `TEXT_TITLE_1` | `32px` | KPI figures, hero display titles |
| `LYRICS_SIDE` | `20px` | Right-sidebar Apple Music-style synced lyrics |
| `LYRICS_FULLSCREEN` | `34px` | Fullscreen Apple Music-style synced lyrics |

## 3. Border Radius Scale (5 Roles)

| Token | Value | Use |
| --- | --- | --- |
| `RADIUS_NONE` | `0px` | Full-bleed bars, edge-to-edge dividers |
| `RADIUS_SM` | `4px` | Mini badges, small artwork thumbnails (`<= 36px`), progress bars |
| `RADIUS_MD` | `8px` | Buttons, list rows, inputs, compact chips, medium artwork |
| `RADIUS_LG` | `12px` | Panels, modals, large artwork, dropdowns |
| `RADIUS_XL` | `16px` | Floating player bar, hero banners, fullscreen cover |
| `RADIUS_PILL` | `999px` | Circular avatars, icon buttons, pill toggles, primary CTAs |

## 4. Adaptive Breakpoints & 24-Column Grid

Computed dynamically from main content width via `LayoutMetrics::for_width(main_w)`:

| Class | Width | `page_px` | `gutter` | `section_gap` | Quality Grid | Dashboard Split | Recap Ratio |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `Compact` | `< 720px` | `16px` | `12px` | `16px` | `2 cols` | Stacked | `24 / 24` |
| `Medium` | `720–1079px` | `24px` | `16px` | `24px` | `3 cols` | Side-by-side | `12 / 12` |
| `Expanded` | `>= 1080px` | `32px` | `16px` | `24px` | `3 cols` | Side-by-side | `10 / 14` |

Settings uses a centered single column capped at `768px` (`24 × 32px`).

## 5. Accessibility & Contrast (WCAG 2.1 AA)

Every built-in theme in `theme.rs` is unit-tested against:
- Primary text vs background: **`>= 7.0:1`**
- Muted text vs background: **`>= 4.5:1`**
- Secondary muted (`muted2`) vs background: **`>= 4.2:1`**
- Accent foreground vs accent fill: **`>= 4.5:1`**

## 6. HiDPI Cover Art Pipeline

GPUI's D3D11 atlas operates with `MipLevels: 1`. To guarantee crisp, shimmer-free covers across `1×–2×` displays:
1. Resolve Electron `150×150` `t-*.webp` thumbnails to full-resolution sibling `.jpg`/`.jpeg`/`.png` files when larger.
2. When cached art is missing or `< 360px`, extract the highest-resolution embedded cover directly from the audio file via `lofty` (or folder cover).
3. Decode and downscale off the UI thread on a bounded 4-worker pool using SIMD **Lanczos3** (`fast_image_resize`) into HiDPI mip buckets:
   - `Tiny` (`<= 48px` → `96px`)
   - `Card` (`<= 210px` → `384px`)
   - `Hero` (`<= 360px` → `640px`, Cover Flow `640px`, Backdrop Hero `616px`)
   - `Full` (`> 360px` → `1024px`)

## 7. Automated Enforcement

Run `python native/tools/design_audit.py` to verify **0 off-scale spacing, typography, or border-radius literals** across `native/crates/lokal-ui/src/*.rs`.
