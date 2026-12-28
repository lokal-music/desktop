//! Unified Design System tokens synthesized from 6 professional systems:
//! - **Apple HIG** (base): clarity, borderless dark canvas, desktop type hierarchy, WCAG AA
//! - **Microsoft Fluent 2** + **Atlassian** + **IBM Carbon**: strict single **4px / 8px** spacing scale
//! - **Google Material 3**: adaptive window size classes (`Compact`, `Medium`, `Expanded`)
//! - **Ant Design**: 24-column dashboard layout ratios (`settings_max_w = 768px = 24 × 32px`)

// ---------------------------------------------------------------------------
// Spacing Scale (Strict 4px/8px grid — NO mixed 5px/6px/7px/9px/10px/14px!)
// ---------------------------------------------------------------------------
pub const SPACE_0: f32 = 0.0;
pub const SPACE_05: f32 = 2.0; // Hairline micro-stacking only
pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_6: f32 = 24.0;
pub const SPACE_8: f32 = 32.0;
pub const SPACE_12: f32 = 48.0;

/// Scroll bottom clearance above the floating glass player bar (`80px + 12px + 12px`).
pub const FLOATING_BAR_CLEARANCE: f32 = 104.0;
pub const LYRICS_SIDE_CLEARANCE: f32 = 112.0;
pub const LYRICS_FS_CLEARANCE: f32 = 144.0;

// ---------------------------------------------------------------------------
// Typography Scale (7 Apple HIG desktop roles + 2 Apple Music lyrics roles)
// ---------------------------------------------------------------------------
pub const TEXT_CAPTION: f32 = 11.0;
pub const TEXT_FOOTNOTE: f32 = 12.0;
pub const TEXT_BODY: f32 = 13.0;
pub const TEXT_CALLOUT: f32 = 15.0;
pub const TEXT_TITLE_3: f32 = 18.0;
pub const TEXT_TITLE_2: f32 = 24.0;
pub const TEXT_TITLE_1: f32 = 32.0;
pub const LYRICS_SIDE: f32 = 20.0;
pub const LYRICS_FULLSCREEN: f32 = 34.0;

// ---------------------------------------------------------------------------
// Border Radius Scale (5 Fluent 2 / Apple HIG roles)
// ---------------------------------------------------------------------------
pub const RADIUS_NONE: f32 = 0.0;
pub const RADIUS_SM: f32 = 4.0;
pub const RADIUS_MD: f32 = 8.0;
pub const RADIUS_LG: f32 = 12.0;
pub const RADIUS_XL: f32 = 16.0;
pub const RADIUS_PILL: f32 = 999.0;

// ---------------------------------------------------------------------------
// Adaptive Layouts (Google Material 3 + Ant Design 24-column dashboard grid)
// ---------------------------------------------------------------------------
pub const SETTINGS_MAX_W: f32 = 768.0; // 24 × 32px

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSizeClass {
    Compact,  // < 720px main content width
    Medium,   // 720..1080px
    Expanded, // >= 1080px
}

impl WindowSizeClass {
    #[inline]
    pub fn from_width(main_w: f32) -> Self {
        if main_w < 720.0 {
            Self::Compact
        } else if main_w < 1080.0 {
            Self::Medium
        } else {
            Self::Expanded
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutMetrics {
    pub size_class: WindowSizeClass,
    pub page_px: f32,
    pub page_py: f32,
    pub gutter: f32,
    pub section_gap: f32,
    pub quality_cols: usize,
    pub two_col_dashboard: bool,
    pub recap_left_span: u8,
    pub recap_right_span: u8,
    pub settings_max_w: f32,
}

impl LayoutMetrics {
    pub fn for_width(main_w: f32) -> Self {
        let size_class = WindowSizeClass::from_width(main_w);
        match size_class {
            WindowSizeClass::Compact => Self {
                size_class,
                page_px: SPACE_4,
                page_py: SPACE_4,
                gutter: SPACE_3,
                section_gap: SPACE_4,
                quality_cols: 2,
                two_col_dashboard: false,
                recap_left_span: 24,
                recap_right_span: 24,
                settings_max_w: SETTINGS_MAX_W,
            },
            WindowSizeClass::Medium => Self {
                size_class,
                page_px: SPACE_6,
                page_py: SPACE_6,
                gutter: SPACE_4,
                section_gap: SPACE_6,
                quality_cols: 3,
                two_col_dashboard: true,
                recap_left_span: 12,
                recap_right_span: 12,
                settings_max_w: SETTINGS_MAX_W,
            },
            WindowSizeClass::Expanded => Self {
                size_class,
                page_px: SPACE_8,
                page_py: SPACE_6,
                gutter: SPACE_4,
                section_gap: SPACE_6,
                quality_cols: 3,
                two_col_dashboard: true,
                recap_left_span: 10,
                recap_right_span: 14,
                settings_max_w: SETTINGS_MAX_W,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_tokens_follow_strict_4px_scale() {
        let primary = [
            SPACE_0,
            SPACE_1,
            SPACE_2,
            SPACE_3,
            SPACE_4,
            SPACE_6,
            SPACE_8,
            SPACE_12,
            FLOATING_BAR_CLEARANCE,
            LYRICS_SIDE_CLEARANCE,
            LYRICS_FS_CLEARANCE,
        ];
        for v in primary {
            assert_eq!(v % 4.0, 0.0, "spacing token {v} is not a multiple of 4px");
        }
        assert_eq!(SPACE_05, 2.0);
        assert_eq!(SETTINGS_MAX_W, 24.0 * 32.0);
    }

    #[test]
    fn typography_roles_are_strictly_monotonic() {
        let scale = [
            TEXT_CAPTION,
            TEXT_FOOTNOTE,
            TEXT_BODY,
            TEXT_CALLOUT,
            TEXT_TITLE_3,
            TEXT_TITLE_2,
            TEXT_TITLE_1,
        ];
        for pair in scale.windows(2) {
            assert!(pair[0] < pair[1], "type scale not monotonic: {pair:?}");
        }
        assert_eq!(LYRICS_SIDE, 20.0);
        assert_eq!(LYRICS_FULLSCREEN, 34.0);
    }

    #[test]
    fn layout_metrics_adapt_across_material_size_classes() {
        let compact = LayoutMetrics::for_width(600.0);
        assert_eq!(compact.size_class, WindowSizeClass::Compact);
        assert_eq!(compact.quality_cols, 2);
        assert!(!compact.two_col_dashboard);
        assert_eq!(compact.recap_left_span, 24);

        let medium = LayoutMetrics::for_width(880.0);
        assert_eq!(medium.size_class, WindowSizeClass::Medium);
        assert_eq!(medium.quality_cols, 3);
        assert!(medium.two_col_dashboard);
        assert_eq!(medium.recap_left_span + medium.recap_right_span, 24);

        let expanded = LayoutMetrics::for_width(1200.0);
        assert_eq!(expanded.size_class, WindowSizeClass::Expanded);
        assert_eq!(expanded.page_px, SPACE_8);
        assert_eq!(expanded.recap_left_span, 10);
        assert_eq!(expanded.recap_right_span, 14);
        assert_eq!(expanded.recap_left_span + expanded.recap_right_span, 24);
    }
}
