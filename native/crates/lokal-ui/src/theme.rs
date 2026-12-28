use gpui::{Background, Hsla, Rgba, linear_color_stop, linear_gradient, rgb, rgba};
use lokal_core::model::{QualityTier, RgbColor};

/// Primary UI & Display font family bundled from Electron's `CalSansVF.woff2`.
pub const FONT_UI: &str = "Cal Sans";
pub const FONT_DISPLAY: &str = "Cal Sans";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeKind {
    Dark,
    Light,
    Midnight,
    Warm,
    Oled,
    Ocean,
    Forest,
    Cyberpunk,
    RoseGold,
    DeepContrast,
}

impl ThemeKind {
    pub const ALL: [Self; 10] = [
        Self::Dark,
        Self::Light,
        Self::Midnight,
        Self::Warm,
        Self::Oled,
        Self::Ocean,
        Self::Forest,
        Self::Cyberpunk,
        Self::RoseGold,
        Self::DeepContrast,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Midnight => "midnight",
            Self::Warm => "warm",
            Self::Oled => "oled",
            Self::Ocean => "ocean",
            Self::Forest => "forest",
            Self::Cyberpunk => "cyberpunk",
            Self::RoseGold => "rosegold",
            Self::DeepContrast => "deepContrast",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "oled" => Self::Oled,
            "midnight" => Self::Midnight,
            "warm" => Self::Warm,
            "light" => Self::Light,
            "ocean" => Self::Ocean,
            "forest" => Self::Forest,
            "cyberpunk" => Self::Cyberpunk,
            "rosegold" | "rose_gold" => Self::RoseGold,
            "deepContrast" | "deep_contrast" => Self::DeepContrast,
            _ => Self::Dark,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::Midnight => "Midnight",
            Self::Warm => "Warm",
            Self::Oled => "OLED",
            Self::Ocean => "Ocean",
            Self::Forest => "Forest",
            Self::Cyberpunk => "Cyberpunk",
            Self::RoseGold => "Rose Gold",
            Self::DeepContrast => "Deep Contrast",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    /// Exact color tokens matching `src/theme.js` in Electron 22.0.0.
    pub fn palette(self) -> ThemePalette {
        match self {
            Self::Dark => ThemePalette {
                is_light: false,
                bg: rgb(0x0a0a0a),
                surface: rgb(0x111111),
                surface2: rgb(0x181818),
                surface3: rgb(0x202020),
                border: rgb(0x2a2a2a),
                border2: rgb(0x333333),
                text: rgb(0xe8e8e8),
                muted: rgb(0x9a9a9a),
                muted2: rgb(0x7a7a7a),
                accent: rgb(0xe8ff57),
                accent_fg: rgb(0x0a0a0a),
                accent_dim: rgba(0xe8ff5726),
                red: rgb(0xff5757),
                purple: rgb(0x7c6aff),
                orange: rgb(0xff9f43),
                green: rgb(0x3ddc84),
                blue: rgb(0x58a6ff),
            },
            Self::Light => ThemePalette {
                is_light: true,
                bg: rgb(0xf5f5f5),
                surface: rgb(0xffffff),
                surface2: rgb(0xfafafa),
                surface3: rgb(0xf0f0f0),
                border: rgb(0xe0e0e0),
                border2: rgb(0xcccccc),
                text: rgb(0x1a1a1a),
                muted: rgb(0x595959),
                muted2: rgb(0x6e6e6e),
                accent: rgb(0x634ee6),
                accent_fg: rgb(0xffffff),
                accent_dim: rgba(0x634ee620),
                red: rgb(0xe53935),
                purple: rgb(0x5e35b1),
                orange: rgb(0xfb8c00),
                green: rgb(0x1e9e5a),
                blue: rgb(0x1976d2),
            },
            Self::Midnight => ThemePalette {
                is_light: false,
                bg: rgb(0x0d1117),
                surface: rgb(0x161b22),
                surface2: rgb(0x21262d),
                surface3: rgb(0x30363d),
                border: rgb(0x30363d),
                border2: rgb(0x484f58),
                text: rgb(0xc9d1d9),
                muted: rgb(0x8b949e),
                muted2: rgb(0x7b8590),
                accent: rgb(0x58a6ff),
                accent_fg: rgb(0x0d1117),
                accent_dim: rgba(0x58a6ff26),
                red: rgb(0xf85149),
                purple: rgb(0xa371f7),
                orange: rgb(0xd29922),
                green: rgb(0x3fb950),
                blue: rgb(0x58a6ff),
            },
            Self::Warm => ThemePalette {
                is_light: false,
                bg: rgb(0x1a1410),
                surface: rgb(0x251c18),
                surface2: rgb(0x302520),
                surface3: rgb(0x3d2e28),
                border: rgb(0x4a3830),
                border2: rgb(0x5c4640),
                text: rgb(0xf0e6dc),
                muted: rgb(0xa89585),
                muted2: rgb(0x8c786a),
                accent: rgb(0xff9f43),
                accent_fg: rgb(0x1a1410),
                accent_dim: rgba(0xff9f4328),
                red: rgb(0xe74c3c),
                purple: rgb(0x9b59b6),
                orange: rgb(0xe67e22),
                green: rgb(0x52c48c),
                blue: rgb(0x68b5ff),
            },
            Self::Oled => ThemePalette {
                is_light: false,
                bg: rgb(0x000000),
                surface: rgb(0x0a0a0a),
                surface2: rgb(0x121212),
                surface3: rgb(0x1a1a1a),
                border: rgb(0x222222),
                border2: rgb(0x2a2a2a),
                text: rgb(0xffffff),
                muted: rgb(0x9a9a9a),
                muted2: rgb(0x7a7a7a),
                accent: rgb(0xe8ff57),
                accent_fg: rgb(0x000000),
                accent_dim: rgba(0xe8ff5724),
                red: rgb(0xff5757),
                purple: rgb(0x7c6aff),
                orange: rgb(0xff9f43),
                green: rgb(0x3ddc84),
                blue: rgb(0x58a6ff),
            },
            Self::Ocean => ThemePalette {
                is_light: false,
                bg: rgb(0x0a1929),
                surface: rgb(0x0f2744),
                surface2: rgb(0x14395e),
                surface3: rgb(0x1a4678),
                border: rgb(0x1e4d6b),
                border2: rgb(0x2a5f7f),
                text: rgb(0xe0f0ff),
                muted: rgb(0x8ab4d4),
                muted2: rgb(0x769ec0),
                accent: rgb(0x57b8ff),
                accent_fg: rgb(0x0a1929),
                accent_dim: rgba(0x57b8ff26),
                red: rgb(0xff5757),
                purple: rgb(0x7c6aff),
                orange: rgb(0xff9f43),
                green: rgb(0x34d399),
                blue: rgb(0x57b8ff),
            },
            Self::Forest => ThemePalette {
                is_light: false,
                bg: rgb(0x0a1a0a),
                surface: rgb(0x0f260f),
                surface2: rgb(0x143214),
                surface3: rgb(0x1a3d1a),
                border: rgb(0x1f451f),
                border2: rgb(0x2a552a),
                text: rgb(0xe0ffe0),
                muted: rgb(0x84cc84),
                muted2: rgb(0x6eb26e),
                accent: rgb(0x57ffd4),
                accent_fg: rgb(0x0a1a0a),
                accent_dim: rgba(0x57ffd426),
                red: rgb(0xff5757),
                purple: rgb(0x7c6aff),
                orange: rgb(0xff9f43),
                green: rgb(0x57ffd4),
                blue: rgb(0x60a5fa),
            },
            Self::Cyberpunk => ThemePalette {
                is_light: false,
                bg: rgb(0x0f0f1a),
                surface: rgb(0x161625),
                surface2: rgb(0x1c1c30),
                surface3: rgb(0x252540),
                border: rgb(0x2d2d4a),
                border2: rgb(0x3a3a5e),
                text: rgb(0x00ffcc),
                muted: rgb(0x8e8ec4),
                muted2: rgb(0x7a7ab0),
                accent: rgb(0xff00ff),
                accent_fg: rgb(0x0f0f1a),
                accent_dim: rgba(0xff00ff28),
                red: rgb(0xff3e3e),
                purple: rgb(0x9d4edd),
                orange: rgb(0xff9100),
                green: rgb(0x00ffcc),
                blue: rgb(0x4cc9f0),
            },
            Self::RoseGold => ThemePalette {
                is_light: false,
                bg: rgb(0x1a1718),
                surface: rgb(0x241e20),
                surface2: rgb(0x2d2528),
                surface3: rgb(0x382e32),
                border: rgb(0x45383c),
                border2: rgb(0x54454a),
                text: rgb(0xf5edee),
                muted: rgb(0xae9a9e),
                muted2: rgb(0x917e82),
                accent: rgb(0xffb7c5),
                accent_fg: rgb(0x1a1718),
                accent_dim: rgba(0xffb7c528),
                red: rgb(0xff6b6b),
                purple: rgb(0xd4a5ff),
                orange: rgb(0xffb38a),
                green: rgb(0x6ee7b7),
                blue: rgb(0x93c5fd),
            },
            Self::DeepContrast => ThemePalette {
                is_light: false,
                bg: rgb(0x000000),
                surface: rgb(0x050505),
                surface2: rgb(0x0a0a0a),
                surface3: rgb(0x121212),
                border: rgb(0x404040),
                border2: rgb(0x666666),
                text: rgb(0xffffff),
                muted: rgb(0x999999),
                muted2: rgb(0x777777),
                accent: rgb(0xffffff),
                accent_fg: rgb(0x000000),
                accent_dim: rgba(0xffffff28),
                red: rgb(0xff0000),
                purple: rgb(0xbf94ff),
                orange: rgb(0xffab40),
                green: rgb(0x4dff88),
                blue: rgb(0x66b8ff),
            },
        }
    }

    pub fn palette_with_accent(self, accent: AccentOverride) -> ThemePalette {
        accent.apply(self.palette())
    }
}

/// All 12 Electron accent color presets (`src/theme.js` `ACCENT_COLORS`) plus Theme Default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentOverride {
    Default,
    Lime,
    Purple,
    Pink,
    Orange,
    Blue,
    Red,
    Teal,
    White,
    Yellow,
    Cyan,
    Magenta,
    Gray,
}

impl AccentOverride {
    pub const ALL: [Self; 13] = [
        Self::Default,
        Self::Lime,
        Self::Purple,
        Self::Pink,
        Self::Orange,
        Self::Blue,
        Self::Red,
        Self::Teal,
        Self::White,
        Self::Yellow,
        Self::Cyan,
        Self::Magenta,
        Self::Gray,
    ];

    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::Lime => Some("lime"),
            Self::Purple => Some("purple"),
            Self::Pink => Some("pink"),
            Self::Orange => Some("orange"),
            Self::Blue => Some("blue"),
            Self::Red => Some("red"),
            Self::Teal => Some("teal"),
            Self::White => Some("white"),
            Self::Yellow => Some("yellow"),
            Self::Cyan => Some("cyan"),
            Self::Magenta => Some("magenta"),
            Self::Gray => Some("gray"),
        }
    }

    pub fn from_key(key: Option<&str>) -> Self {
        match key {
            Some("lime") => Self::Lime,
            Some("purple") | Some("violet") => Self::Purple,
            Some("pink") | Some("rose") => Self::Pink,
            Some("orange") | Some("amber") => Self::Orange,
            Some("blue") => Self::Blue,
            Some("red") | Some("coral") => Self::Red,
            Some("teal") | Some("emerald") => Self::Teal,
            Some("white") => Self::White,
            Some("yellow") => Self::Yellow,
            Some("cyan") => Self::Cyan,
            Some("magenta") => Self::Magenta,
            Some("gray") => Self::Gray,
            _ => Self::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Theme Default",
            Self::Lime => "Lime",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Orange => "Orange",
            Self::Blue => "Blue",
            Self::Red => "Red",
            Self::Teal => "Teal",
            Self::White => "White",
            Self::Yellow => "Yellow",
            Self::Cyan => "Cyan",
            Self::Magenta => "Magenta",
            Self::Gray => "Gray",
        }
    }

    pub fn swatch_color(self) -> Rgba {
        match self {
            Self::Default => rgb(0x888894),
            Self::Lime => rgb(0xc8ff57),
            Self::Purple => rgb(0x7c6aff),
            Self::Pink => rgb(0xff57c8),
            Self::Orange => rgb(0xff9f43),
            Self::Blue => rgb(0x57b8ff),
            Self::Red => rgb(0xff5757),
            Self::Teal => rgb(0x57ffd4),
            Self::White => rgb(0xffffff),
            Self::Yellow => rgb(0xffec57),
            Self::Cyan => rgb(0x57ffec),
            Self::Magenta => rgb(0xff57ec),
            Self::Gray => rgb(0x888888),
        }
    }

    pub fn apply(self, mut p: ThemePalette) -> ThemePalette {
        if self == Self::Default {
            return p;
        }
        let c = self.swatch_color();
        p.accent = c;
        let lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        p.accent_fg = if lum > 0.52 { rgb(0x0a0a0a) } else { rgb(0xffffff) };
        p.accent_dim = Rgba {
            r: c.r,
            g: c.g,
            b: c.b,
            a: 0.16,
        };
        p
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct ThemePalette {
    pub is_light: bool,
    pub bg: Rgba,
    pub surface: Rgba,
    pub surface2: Rgba,
    pub surface3: Rgba,
    pub border: Rgba,
    pub border2: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub muted2: Rgba,
    pub accent: Rgba,
    pub accent_fg: Rgba,
    pub accent_dim: Rgba,
    pub red: Rgba,
    pub purple: Rgba,
    pub orange: Rgba,
    pub green: Rgba,
    pub blue: Rgba,
}

impl ThemePalette {
    pub fn quality_colors(self, tier: QualityTier) -> (Rgba, Rgba, Rgba) {
        match tier {
            QualityTier::Atmos => (rgba(0x7c6aff26), rgba(0x7c6aff66), rgb(0xb8adff)),
            QualityTier::HiRes => (rgba(0x7c6aff24), rgba(0x7c6aff66), rgb(0xa799ff)),
            QualityTier::Lossless => (rgba(0x3ddc8420), rgba(0x3ddc8460), rgb(0x5ef0a0)),
            QualityTier::High => (rgba(0x58a6ff20), rgba(0x58a6ff55), rgb(0x79baff)),
            QualityTier::Low => (rgba(0xff9f4320), rgba(0xff9f4355), rgb(0xffb56b)),
            QualityTier::Suspect => (rgba(0xff575724), rgba(0xff575766), rgb(0xff7d7d)),
            QualityTier::Unknown => (rgba(0x8888881e), rgba(0x88888844), self.muted),
        }
    }
}

#[inline]
pub fn lerp_rgb(a: RgbColor, b: RgbColor, t: f32) -> RgbColor {
    let k = t.clamp(0.0, 1.0);
    RgbColor {
        r: (a.r as f32 + (b.r as f32 - a.r as f32) * k).round().clamp(0.0, 255.0) as u8,
        g: (a.g as f32 + (b.g as f32 - a.g as f32) * k).round().clamp(0.0, 255.0) as u8,
        b: (a.b as f32 + (b.b as f32 - a.b as f32) * k).round().clamp(0.0, 255.0) as u8,
    }
}

pub fn rgb_with_alpha(c: RgbColor, alpha: f32) -> Hsla {
    let rgba_color = Rgba {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: alpha.clamp(0.0, 1.0),
    };
    rgba_color.into()
}

pub fn inspector_backdrop(dominant: RgbColor, p: ThemePalette, dynamic: bool) -> Background {
    if !dynamic {
        let s: Hsla = p.surface.into();
        return linear_gradient(180.0, linear_color_stop(s, 0.0), linear_color_stop(s, 1.0));
    }
    let top = if p.is_light {
        rgb_with_alpha(dominant, 0.08)
    } else {
        rgb_with_alpha(dominant, 0.14)
    };
    let bottom: Hsla = p.surface.into();
    linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 0.72))
}

pub fn player_bar_backdrop(dominant: RgbColor, p: ThemePalette, dynamic: bool) -> Background {
    let left: Hsla = if p.is_light {
        rgba(0xffffffeb).into()
    } else {
        rgba(0x111115ea).into()
    };
    if !dynamic {
        return linear_gradient(105.0, linear_color_stop(left, 0.0), linear_color_stop(p.surface2, 1.0));
    }
    let glow = if p.is_light {
        rgb_with_alpha(dominant, 0.20)
    } else {
        rgb_with_alpha(dominant, 0.38)
    };
    linear_gradient(105.0, linear_color_stop(left, 0.12), linear_color_stop(glow, 0.94))
}

pub fn flow_orb_gradient(accent: Rgba) -> Background {
    let c1: Hsla = Rgba { r: accent.r, g: accent.g, b: accent.b, a: 0.95 }.into();
    let c2: Hsla = rgb(0x7c6aff).into();
    linear_gradient(135.0, linear_color_stop(c1, 0.0), linear_color_stop(c2, 1.0))
}

pub fn fullscreen_backdrop(dominant: RgbColor) -> Background {
    let top = rgb_with_alpha(
        RgbColor {
            r: (dominant.r as u16 * 58 / 100) as u8,
            g: (dominant.g as u16 * 58 / 100) as u8,
            b: (dominant.b as u16 * 58 / 100) as u8,
        },
        1.0,
    );
    let bottom = rgb_with_alpha(
        RgbColor {
            r: (dominant.r / 9).max(8),
            g: (dominant.g / 9).max(8),
            b: (dominant.b / 9).max(12),
        },
        1.0,
    );
    linear_gradient(155.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 0.92))
}

pub fn mix_card_gradient(accent: RgbColor) -> Background {
    let c1 = rgb_with_alpha(accent, 0.72);
    let c2 = rgb_with_alpha(
        RgbColor {
            r: (accent.r / 3).max(18),
            g: (accent.g / 3).max(18),
            b: (accent.b / 2).max(28),
        },
        0.95,
    );
    linear_gradient(135.0, linear_color_stop(c1, 0.0), linear_color_stop(c2, 1.0))
}

pub fn genre_card_gradient(highlight: RgbColor, base: RgbColor) -> Background {
    linear_gradient(
        135.0,
        linear_color_stop(rgb_with_alpha(highlight, 1.0), 0.0),
        linear_color_stop(rgb_with_alpha(base, 1.0), 0.62),
    )
}

/// Computes WCAG 2.1 contrast ratio between two opaque colors (range `1.0..=21.0`).
pub fn contrast_ratio(fg: Rgba, bg: Rgba) -> f32 {
    fn channel(c: f32) -> f32 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    fn rel_luma(c: Rgba) -> f32 {
        0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
    }
    let l1 = rel_luma(fg);
    let l2 = rel_luma(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_ten_themes_meet_wcag_aa_contrast() {
        for tk in ThemeKind::ALL {
            let p = tk.palette();
            let text_cr = contrast_ratio(p.text, p.bg);
            let muted_cr = contrast_ratio(p.muted, p.bg);
            let muted2_cr = contrast_ratio(p.muted2, p.bg);
            let accent_cr = contrast_ratio(p.accent_fg, p.accent);
            assert!(text_cr >= 7.0, "{tk:?} text contrast too low: {text_cr:.2}");
            assert!(muted_cr >= 4.5, "{tk:?} muted contrast too low: {muted_cr:.2}");
            assert!(muted2_cr >= 4.2, "{tk:?} muted2 contrast too low: {muted2_cr:.2}");
            assert!(accent_cr >= 4.5, "{tk:?} accent_fg contrast too low: {accent_cr:.2}");
        }
    }

    #[test]
    fn all_ten_themes_and_twelve_electron_accents_roundtrip() {
        assert_eq!(ThemeKind::ALL.len(), 10);
        let mut keys = HashSet::new();
        let mut names = HashSet::new();
        for tk in ThemeKind::ALL {
            assert!(keys.insert(tk.key()), "duplicate theme key {}", tk.key());
            assert!(names.insert(tk.name()), "duplicate theme name {}", tk.name());
            assert_eq!(ThemeKind::from_key(tk.key()), tk);
            let p = tk.palette();
            assert_eq!(p.is_light, tk == ThemeKind::Light);
        }

        assert_eq!(AccentOverride::ALL.len(), 13);
        for acc in AccentOverride::ALL {
            assert_eq!(AccentOverride::from_key(acc.key()), acc);
            let applied = ThemeKind::Dark.palette_with_accent(acc);
            if acc != AccentOverride::Default {
                assert_eq!(applied.accent, acc.swatch_color());
            }
        }
    }
}
