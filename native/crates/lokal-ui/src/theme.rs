use gpui::{Background, Hsla, Rgba, linear_color_stop, linear_gradient, rgb, rgba};
use lokal_core::model::{QualityTier, RgbColor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeKind {
    Dark,
    Oled,
    Midnight,
    Warm,
    Light,
    Ocean,
    Forest,
    Cyberpunk,
    RoseGold,
    DeepContrast,
}

impl ThemeKind {
    pub const ALL: [Self; 10] = [
        Self::Dark,
        Self::Oled,
        Self::Midnight,
        Self::Warm,
        Self::Light,
        Self::Ocean,
        Self::Forest,
        Self::Cyberpunk,
        Self::RoseGold,
        Self::DeepContrast,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Oled => "oled",
            Self::Midnight => "midnight",
            Self::Warm => "warm",
            Self::Light => "light",
            Self::Ocean => "ocean",
            Self::Forest => "forest",
            Self::Cyberpunk => "cyberpunk",
            Self::RoseGold => "rose_gold",
            Self::DeepContrast => "deep_contrast",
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
            "rose_gold" => Self::RoseGold,
            "deep_contrast" => Self::DeepContrast,
            _ => Self::Dark,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Oled => "OLED",
            Self::Midnight => "Midnight",
            Self::Warm => "Warm",
            Self::Light => "Light",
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

    pub fn palette(self) -> ThemePalette {
        match self {
            Self::Dark => ThemePalette {
                is_light: false,
                bg: rgb(0x0a0a0a),
                surface: rgb(0x111111),
                surface2: rgb(0x181818),
                surface3: rgb(0x222222),
                border: rgb(0x262626),
                border2: rgb(0x343434),
                text: rgb(0xececec),
                muted: rgb(0x8a8a8a),
                muted2: rgb(0x565656),
                accent: rgb(0xe8ff57),
                accent_fg: rgb(0x0a0a0a),
                accent_dim: rgba(0xe8ff5726),
                red: rgb(0xff5757),
                purple: rgb(0x7c6aff),
                orange: rgb(0xff9f43),
                green: rgb(0x3ddc84),
                blue: rgb(0x58a6ff),
            },
            Self::Oled => ThemePalette {
                is_light: false,
                bg: rgb(0x000000),
                surface: rgb(0x090909),
                surface2: rgb(0x121212),
                surface3: rgb(0x1b1b1b),
                border: rgb(0x202020),
                border2: rgb(0x2e2e2e),
                text: rgb(0xffffff),
                muted: rgb(0x888888),
                muted2: rgb(0x525252),
                accent: rgb(0xe8ff57),
                accent_fg: rgb(0x000000),
                accent_dim: rgba(0xe8ff5724),
                red: rgb(0xff5757),
                purple: rgb(0x7c6aff),
                orange: rgb(0xff9f43),
                green: rgb(0x3ddc84),
                blue: rgb(0x58a6ff),
            },
            Self::Midnight => ThemePalette {
                is_light: false,
                bg: rgb(0x0d1117),
                surface: rgb(0x161b22),
                surface2: rgb(0x1f252e),
                surface3: rgb(0x2b323d),
                border: rgb(0x30363d),
                border2: rgb(0x484f58),
                text: rgb(0xd0d7de),
                muted: rgb(0x8b949e),
                muted2: rgb(0x6e7681),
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
                bg: rgb(0x16110d),
                surface: rgb(0x211915),
                surface2: rgb(0x2c221d),
                surface3: rgb(0x392c25),
                border: rgb(0x45352d),
                border2: rgb(0x5a453c),
                text: rgb(0xf2e8de),
                muted: rgb(0xa99686),
                muted2: rgb(0x7b6a5f),
                accent: rgb(0xff9f43),
                accent_fg: rgb(0x16110d),
                accent_dim: rgba(0xff9f4328),
                red: rgb(0xe74c3c),
                purple: rgb(0xa277ff),
                orange: rgb(0xff9f43),
                green: rgb(0x52c48c),
                blue: rgb(0x68b5ff),
            },
            Self::Light => ThemePalette {
                is_light: true,
                bg: rgb(0xf4f4f6),
                surface: rgb(0xffffff),
                surface2: rgb(0xf8f8fa),
                surface3: rgb(0xededf2),
                border: rgb(0xe0e0e6),
                border2: rgb(0xcacad4),
                text: rgb(0x16161a),
                muted: rgb(0x63636e),
                muted2: rgb(0x9595a2),
                accent: rgb(0x7c6aff),
                accent_fg: rgb(0xffffff),
                accent_dim: rgba(0x7c6aff20),
                red: rgb(0xe53935),
                purple: rgb(0x5e35b1),
                orange: rgb(0xfb8c00),
                green: rgb(0x1e9e5a),
                blue: rgb(0x1976d2),
            },
            Self::Ocean => ThemePalette {
                is_light: false,
                bg: rgb(0x07131c),
                surface: rgb(0x0c1d2a),
                surface2: rgb(0x12293b),
                surface3: rgb(0x19374e),
                border: rgb(0x1e405a),
                border2: rgb(0x2c5678),
                text: rgb(0xe4f3fc),
                muted: rgb(0x88afc9),
                muted2: rgb(0x587b94),
                accent: rgb(0x38bdf8),
                accent_fg: rgb(0x06131c),
                accent_dim: rgba(0x38bdf826),
                red: rgb(0xf87171),
                purple: rgb(0x818cf8),
                orange: rgb(0xfbbf24),
                green: rgb(0x34d399),
                blue: rgb(0x38bdf8),
            },
            Self::Forest => ThemePalette {
                is_light: false,
                bg: rgb(0x08120e),
                surface: rgb(0x0e1c16),
                surface2: rgb(0x152820),
                surface3: rgb(0x1d352a),
                border: rgb(0x234033),
                border2: rgb(0x325746),
                text: rgb(0xe6f4ec),
                muted: rgb(0x89ab98),
                muted2: rgb(0x597565),
                accent: rgb(0x4ade80),
                accent_fg: rgb(0x06120b),
                accent_dim: rgba(0x4ade8026),
                red: rgb(0xf87171),
                purple: rgb(0xa78bfa),
                orange: rgb(0xfbbf24),
                green: rgb(0x4ade80),
                blue: rgb(0x60a5fa),
            },
            Self::Cyberpunk => ThemePalette {
                is_light: false,
                bg: rgb(0x0d0814),
                surface: rgb(0x160e22),
                surface2: rgb(0x201533),
                surface3: rgb(0x2d1e47),
                border: rgb(0x3c275e),
                border2: rgb(0x553685),
                text: rgb(0xf6edff),
                muted: rgb(0xb096cc),
                muted2: rgb(0x765e91),
                accent: rgb(0x00f5d4),
                accent_fg: rgb(0x090510),
                accent_dim: rgba(0x00f5d428),
                red: rgb(0xff2e97),
                purple: rgb(0xb565ff),
                orange: rgb(0xff9f1c),
                green: rgb(0x00f5d4),
                blue: rgb(0x4cc9f0),
            },
            Self::RoseGold => ThemePalette {
                is_light: false,
                bg: rgb(0x150e12),
                surface: rgb(0x20151b),
                surface2: rgb(0x2c1d25),
                surface3: rgb(0x3a2631),
                border: rgb(0x472f3c),
                border2: rgb(0x614052),
                text: rgb(0xfaedf3),
                muted: rgb(0xb896a6),
                muted2: rgb(0x806270),
                accent: rgb(0xf4a2b8),
                accent_fg: rgb(0x180e13),
                accent_dim: rgba(0xf4a2b828),
                red: rgb(0xfb7185),
                purple: rgb(0xc084fc),
                orange: rgb(0xfdba74),
                green: rgb(0x6ee7b7),
                blue: rgb(0x93c5fd),
            },
            Self::DeepContrast => ThemePalette {
                is_light: false,
                bg: rgb(0x000000),
                surface: rgb(0x0a0a0a),
                surface2: rgb(0x141414),
                surface3: rgb(0x202020),
                border: rgb(0x4a4a4a),
                border2: rgb(0x707070),
                text: rgb(0xffffff),
                muted: rgb(0xc8c8c8),
                muted2: rgb(0x909090),
                accent: rgb(0xffe600),
                accent_fg: rgb(0x000000),
                accent_dim: rgba(0xffe60030),
                red: rgb(0xff4d4d),
                purple: rgb(0xb39dff),
                orange: rgb(0xffb833),
                green: rgb(0x4dff88),
                blue: rgb(0x66b8ff),
            },
        }
    }

    pub fn palette_with_accent(self, accent: AccentOverride) -> ThemePalette {
        accent.apply(self.palette())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentOverride {
    Default,
    AcidLime,
    ElectricViolet,
    CyberCyan,
    SunsetCoral,
    Emerald,
    Rose,
    Amber,
}

impl AccentOverride {
    pub const ALL: [Self; 8] = [
        Self::Default,
        Self::AcidLime,
        Self::ElectricViolet,
        Self::CyberCyan,
        Self::SunsetCoral,
        Self::Emerald,
        Self::Rose,
        Self::Amber,
    ];

    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::AcidLime => Some("lime"),
            Self::ElectricViolet => Some("violet"),
            Self::CyberCyan => Some("cyan"),
            Self::SunsetCoral => Some("coral"),
            Self::Emerald => Some("emerald"),
            Self::Rose => Some("rose"),
            Self::Amber => Some("amber"),
        }
    }

    pub fn from_key(key: Option<&str>) -> Self {
        match key {
            Some("lime") => Self::AcidLime,
            Some("violet") => Self::ElectricViolet,
            Some("cyan") => Self::CyberCyan,
            Some("coral") => Self::SunsetCoral,
            Some("emerald") => Self::Emerald,
            Some("rose") => Self::Rose,
            Some("amber") => Self::Amber,
            _ => Self::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Theme Default",
            Self::AcidLime => "Acid Lime",
            Self::ElectricViolet => "Electric Violet",
            Self::CyberCyan => "Cyber Cyan",
            Self::SunsetCoral => "Sunset Coral",
            Self::Emerald => "Emerald",
            Self::Rose => "Rose",
            Self::Amber => "Amber",
        }
    }

    pub fn swatch_color(self) -> Rgba {
        match self {
            Self::Default => rgb(0x888894),
            Self::AcidLime => rgb(0xe8ff57),
            Self::ElectricViolet => rgb(0x8b5cf6),
            Self::CyberCyan => rgb(0x00e5ff),
            Self::SunsetCoral => rgb(0xff6b6b),
            Self::Emerald => rgb(0x3ddc84),
            Self::Rose => rgb(0xf43f5e),
            Self::Amber => rgb(0xf59e0b),
        }
    }

    pub fn apply(self, mut p: ThemePalette) -> ThemePalette {
        match self {
            Self::Default => p,
            Self::AcidLime => {
                p.accent = rgb(0xe8ff57);
                p.accent_fg = rgb(0x0a0a0a);
                p.accent_dim = rgba(0xe8ff5728);
                p
            }
            Self::ElectricViolet => {
                p.accent = rgb(0x8b5cf6);
                p.accent_fg = rgb(0xffffff);
                p.accent_dim = rgba(0x8b5cf628);
                p
            }
            Self::CyberCyan => {
                p.accent = rgb(0x00e5ff);
                p.accent_fg = rgb(0x061318);
                p.accent_dim = rgba(0x00e5ff28);
                p
            }
            Self::SunsetCoral => {
                p.accent = rgb(0xff6b6b);
                p.accent_fg = rgb(0x140707);
                p.accent_dim = rgba(0xff6b6b28);
                p
            }
            Self::Emerald => {
                p.accent = rgb(0x3ddc84);
                p.accent_fg = rgb(0x05140c);
                p.accent_dim = rgba(0x3ddc8428);
                p
            }
            Self::Rose => {
                p.accent = rgb(0xf43f5e);
                p.accent_fg = rgb(0xffffff);
                p.accent_dim = rgba(0xf43f5e28);
                p
            }
            Self::Amber => {
                p.accent = rgb(0xf59e0b);
                p.accent_fg = rgb(0x140d03);
                p.accent_dim = rgba(0xf59e0b28);
                p
            }
        }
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
        rgb_with_alpha(dominant, 0.16)
    } else {
        rgb_with_alpha(dominant, 0.34)
    };
    let bottom: Hsla = if p.is_light {
        p.surface.into()
    } else {
        rgb_with_alpha(
            RgbColor {
                r: (dominant.r / 4).max(12),
                g: (dominant.g / 4).max(12),
                b: (dominant.b / 4).max(14),
            },
            0.96,
        )
    };
    linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 0.85))
}

pub fn player_bar_backdrop(dominant: RgbColor, p: ThemePalette, dynamic: bool) -> Background {
    let left: Hsla = if p.is_light {
        rgba(0xffffffea).into()
    } else {
        rgba(0x121216eb).into()
    };
    if !dynamic {
        return linear_gradient(105.0, linear_color_stop(left, 0.0), linear_color_stop(p.surface2, 1.0));
    }
    let glow = if p.is_light {
        rgb_with_alpha(dominant, 0.18)
    } else {
        rgb_with_alpha(dominant, 0.36)
    };
    linear_gradient(105.0, linear_color_stop(left, 0.15), linear_color_stop(glow, 0.92))
}

pub fn fullscreen_backdrop(dominant: RgbColor) -> Background {
    let top = rgb_with_alpha(
        RgbColor {
            r: (dominant.r as u16 * 55 / 100) as u8,
            g: (dominant.g as u16 * 55 / 100) as u8,
            b: (dominant.b as u16 * 55 / 100) as u8,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_ten_themes_and_eight_accent_overrides_roundtrip() {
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

        assert_eq!(AccentOverride::ALL.len(), 8);
        for acc in AccentOverride::ALL {
            assert_eq!(AccentOverride::from_key(acc.key()), acc);
            let applied = ThemeKind::Dark.palette_with_accent(acc);
            if acc != AccentOverride::Default {
                assert_eq!(applied.accent, acc.swatch_color());
            }
        }
    }
}
