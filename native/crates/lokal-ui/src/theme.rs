use gpui::{Background, Hsla, Rgba, linear_color_stop, linear_gradient, rgb, rgba};
use lokal_core::model::{QualityTier, RgbColor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeKind {
    Dark,
    Oled,
    Midnight,
    Warm,
    Light,
}

impl ThemeKind {
    #[allow(dead_code)]
    pub const ALL: [Self; 5] = [
        Self::Dark,
        Self::Oled,
        Self::Midnight,
        Self::Warm,
        Self::Light,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Oled => "OLED",
            Self::Midnight => "Midnight",
            Self::Warm => "Warm",
            Self::Light => "Light",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Oled,
            Self::Oled => Self::Midnight,
            Self::Midnight => Self::Warm,
            Self::Warm => Self::Light,
            Self::Light => Self::Dark,
        }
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
        // (bg, border, text)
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

pub fn inspector_backdrop(dominant: RgbColor, p: ThemePalette) -> Background {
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

pub fn player_bar_backdrop(dominant: RgbColor, p: ThemePalette) -> Background {
    let left: Hsla = if p.is_light {
        rgba(0xffffffea).into()
    } else {
        rgba(0x121216eb).into()
    };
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
