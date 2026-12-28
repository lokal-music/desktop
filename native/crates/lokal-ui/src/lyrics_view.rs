//! 60/120fps Apple Music-style synced lyrics view (1:1 port of Electron `LyricsPanel.jsx`
//! + Mobile `SyncedLyricsView`).
//! Features:
//! - True 32%-anchored smooth animated scroll (`ScrollHandle::bounds_for_item` + exponential ease)
//! - Top (`~30%`) and bottom (`~55%`) spacer children so first & last lines center cleanly
//!   and NEVER disappear off-screen behind the floating player bar
//! - Manual wheel scroll pauses auto-follow for `3200ms` (`BROWSE_IDLE_MS`), restoring 0.82 alpha
//! - Smooth `420ms` cubic-out opacity & size handover (`HANDOVER_MS`)
//! - Per-word/syllable live progress sweep & vertical lift + background vocals + 3-droplet break dots
//! - Interactive Source Picker popover menu & manual LRCLIB Search Drawer

use crate::app::{LokalApp, TextInputTarget};
use crate::theme::ThemePalette;
use crate::widgets::{lyric_break_dots, pill_button};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, ScrollEvent, ScrollHandle, StatefulInteractiveElement, Styled, Window, div,
    point, px, rgb, rgba,
};
use lokal_core::lyrics::LyricsProvider;
use lokal_core::lyrics_physics::{
    FALLOFF_ALPHA, FOCUS_LEAD_S, find_instrumental_breaks, focus_row_until_vocals_finish,
    unit_lift, unit_progress,
};
use lokal_core::model::PlaybackStatus;
use std::time::{Duration, Instant};

pub const ANCHOR_FRACTION: f32 = 0.32;
pub const HANDOVER_MS: f32 = 420.0;
pub const BROWSE_IDLE_MS: u64 = 3200;

#[derive(Debug, Clone)]
pub struct LyricsScrollState {
    pub track_id: Option<String>,
    pub last_focused_idx: Option<usize>,
    pub prev_focused_idx: Option<usize>,
    pub focus_changed_at: Instant,
    pub browsing_until: Option<Instant>,
    pub last_tick: Instant,
}

impl Default for LyricsScrollState {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            track_id: None,
            last_focused_idx: None,
            prev_focused_idx: None,
            focus_changed_at: now - Duration::from_secs(2),
            browsing_until: None,
            last_tick: now,
        }
    }
}

impl LyricsScrollState {
    pub fn on_track_change(&mut self, track_id: Option<&str>, handle: &ScrollHandle) {
        if self.track_id.as_deref() != track_id {
            self.track_id = track_id.map(str::to_string);
            self.last_focused_idx = None;
            self.prev_focused_idx = None;
            self.browsing_until = None;
            self.focus_changed_at = Instant::now() - Duration::from_secs(2);
            handle.set_offset(point(px(0.0), px(0.0)));
        }
    }

    pub fn notify_user_scroll(&mut self) {
        self.browsing_until = Some(Instant::now() + Duration::from_millis(BROWSE_IDLE_MS));
    }

    pub fn clear_browsing(&mut self) {
        self.browsing_until = None;
    }

    pub fn is_browsing(&self, now: Instant) -> bool {
        self.browsing_until.map(|t| now < t).unwrap_or(false)
    }

    pub fn update_focus(&mut self, focused: Option<usize>, now: Instant) {
        if focused != self.last_focused_idx {
            self.prev_focused_idx = self.last_focused_idx;
            self.last_focused_idx = focused;
            self.focus_changed_at = now;
        }
    }

    pub fn handover_ease(&self, now: Instant) -> f32 {
        let raw = (now.duration_since(self.focus_changed_at).as_secs_f32() * 1000.0 / HANDOVER_MS)
            .clamp(0.0, 1.0);
        ease_out_cubic(raw)
    }
}

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Computes the clamped target GPUI `offset.y` (in `[-max_offset_y, 0.0]`) so that
/// the focused row's vertical center lands at `anchor_fraction` (0.32) of the viewport height.
/// Note: GPUI 0.3.0's `bounds_for_item` returns unshifted layout coordinates
/// (`screen_y = row_origin_y + offset.y`), so do NOT add `cur_offset_y`.
pub fn compute_anchored_offset_y(
    vp_origin_y: f32,
    vp_height: f32,
    row_origin_y: f32,
    row_height: f32,
    max_offset_y: f32,
    anchor_fraction: f32,
) -> f32 {
    let anchor_y = vp_origin_y + vp_height * anchor_fraction;
    let row_center_y = row_origin_y + row_height * 0.5;
    (anchor_y - row_center_y).clamp(-max_offset_y.max(0.0), 0.0)
}

#[inline]
pub fn row_alpha_for(
    idx: usize,
    focused: Option<usize>,
    synced: bool,
    browsing: bool,
) -> f32 {
    if !synced {
        return 0.92;
    }
    if browsing {
        return if focused == Some(idx) { 1.0 } else { 0.82 };
    }
    let Some(fi) = focused else {
        return 0.72;
    };
    if fi == idx {
        1.0
    } else {
        let dist = (idx as isize - fi as isize).unsigned_abs();
        FALLOFF_ALPHA[dist.min(FALLOFF_ALPHA.len() - 1)]
    }
}

#[inline]
fn interpolate_row_alpha(
    idx: usize,
    cur_focus: Option<usize>,
    prev_focus: Option<usize>,
    synced: bool,
    browsing: bool,
    ease: f32,
) -> f32 {
    let target = row_alpha_for(idx, cur_focus, synced, browsing);
    if ease >= 0.999 || cur_focus == prev_focus {
        return target;
    }
    let prev = row_alpha_for(idx, prev_focus, synced, browsing);
    prev + (target - prev) * ease
}

fn step_smooth_scroll(
    state: &mut LyricsScrollState,
    handle: &ScrollHandle,
    child_idx: Option<usize>,
    now: Instant,
    is_browsing: bool,
) -> bool {
    let dt = now.duration_since(state.last_tick).as_secs_f32().clamp(0.001, 0.05);
    state.last_tick = now;

    if is_browsing {
        return false;
    }
    let Some(ci) = child_idx else {
        return false;
    };
    let vp = handle.bounds();
    let vp_h = f32::from(vp.size.height);
    if vp_h < 20.0 {
        return false;
    }
    let Some(row_b) = handle.bounds_for_item(ci) else {
        return false;
    };
    let cur_off = handle.offset();
    let max_off = handle.max_offset();
    let cur_y = f32::from(cur_off.y);
    let max_y = f32::from(max_off.y).max(0.0);
    let target_y = compute_anchored_offset_y(
        f32::from(vp.origin.y),
        vp_h,
        f32::from(row_b.origin.y),
        f32::from(row_b.size.height),
        max_y,
        ANCHOR_FRACTION,
    );
    let diff = target_y - cur_y;
    if diff.abs() < 0.6 {
        return false;
    }
    let next_y = if diff.abs() > vp_h * 1.4 {
        target_y
    } else {
        let blend = 1.0 - (-8.5 * dt).exp();
        cur_y + diff * blend
    };
    handle.set_offset(point(cur_off.x, px(next_y)));
    (target_y - next_y).abs() > 0.6
}

pub fn render_apple_lyrics(
    app: &mut LokalApp,
    p: ThemePalette,
    fullscreen: bool,
    window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let offset_ms = app.settings.lyrics_offset_ms;
    let source_pill_label = app
        .current_lyrics
        .as_ref()
        .map(|d| d.source.clone())
        .unwrap_or_else(|| app.lyrics_provider.label().to_string());
    let menu_open = app.lyrics_source_menu_open;
    let search_open = app.lyrics_search_open;

    let toolbar = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .pb(px(12.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .id(if fullscreen { "fs-lyr-search-btn" } else { "in-lyr-search-btn" })
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(8.0))
                        .bg(if search_open { p.accent_dim } else { rgba(0xffffff10) })
                        .hover(|s| s.bg(rgba(0xffffff22)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.lyrics_search_open {
                                this.lyrics_search_open = false;
                                cx.notify();
                            } else {
                                this.open_lyrics_search_drawer(cx);
                            }
                        }))
                        .child(crate::icons::icon(
                            crate::icons::SEARCH,
                            13.0,
                            if search_open { p.accent } else { p.text },
                        )),
                )
                .child(
                    div()
                        .id(if fullscreen { "fs-lyr-import-ico" } else { "in-lyr-import-ico" })
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff10))
                        .hover(|s| s.bg(rgba(0xffffff22)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.import_lyrics_file(cx);
                        }))
                        .child(crate::icons::icon(crate::icons::IMPORT, 13.0, p.muted)),
                )
                .child(
                    div()
                        .id(if fullscreen { "fs-lyr-minus" } else { "in-lyr-minus" })
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff10))
                        .text_size(px(11.0))
                        .text_color(p.muted)
                        .hover(move |s| s.text_color(p.text))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.lyrics_offset_ms = (this.settings.lyrics_offset_ms - 250).clamp(-5000, 5000);
                            this.save_settings();
                            cx.notify();
                        }))
                        .child("−"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(p.muted)
                        .child(if offset_ms == 0 {
                            "0ms".to_string()
                        } else {
                            format!("{offset_ms:+}ms")
                        }),
                )
                .child(
                    div()
                        .id(if fullscreen { "fs-lyr-plus" } else { "in-lyr-plus" })
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff10))
                        .text_size(px(11.0))
                        .text_color(p.muted)
                        .hover(move |s| s.text_color(p.text))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.lyrics_offset_ms = (this.settings.lyrics_offset_ms + 250).clamp(-5000, 5000);
                            this.save_settings();
                            cx.notify();
                        }))
                        .child("+"),
                ),
        )
        .child(
            div()
                .id(if fullscreen { "fs-lyr-prov-menu-btn" } else { "in-lyr-prov-menu-btn" })
                .px(px(12.0))
                .py(px(4.0))
                .rounded(px(999.0))
                .bg(if menu_open { p.accent_dim } else { rgba(0xffffff14) })
                .border_1()
                .border_color(if menu_open { p.accent } else { rgba(0xffffff1c) })
                .text_size(px(11.0))
                .text_color(if menu_open { p.accent } else { p.text })
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0xffffff22)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.lyrics_source_menu_open = !this.lyrics_source_menu_open;
                        cx.notify();
                    }),
                )
                .child(format!("{source_pill_label} ▾")),
        );

    let body = if search_open {
        render_lyrics_search_drawer(app, p, fullscreen, cx)
    } else if let Some(doc) = app.current_lyrics.clone() {
        render_lyrics_scroll_list(app, &doc, p, fullscreen, false, window, cx)
    } else {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(if fullscreen { 20.0 } else { 15.0 }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffffffcc))
                    .child(if app.lyrics_loading {
                        "Searching 7 lyrics providers…"
                    } else {
                        "No lyrics found for this track"
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        pill_button("Search LRCLIB…", true, p)
                            .id(if fullscreen { "fs-lyr-empty-search" } else { "in-lyr-empty-search" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_lyrics_search_drawer(cx);
                            })),
                    )
                    .child(
                        pill_button("Import .lrc / .ttml", false, p)
                            .id(if fullscreen { "fs-lyr-import" } else { "in-lyr-import" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.import_lyrics_file(cx);
                            })),
                    ),
            )
            .into_any_element()
    };

    div()
        .relative()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(toolbar)
        .child(body)
        .when(menu_open, |root| root.child(render_source_picker_popover(app, p, fullscreen, cx)))
        .into_any_element()
}

/// Compact sidebar card lyrics view sharing the exact same 32%-anchored smooth scroll
/// and 420ms handover engine as Fullscreen and the right-sidebar Lyrics tab.
pub fn render_compact_lyrics_card(
    app: &mut LokalApp,
    p: ThemePalette,
    fx: bool,
    window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let card_bg = if fx { rgba(0x0000005c) } else { p.surface2 };
    let card_border = if fx { rgba(0xffffff1a) } else { p.border };

    let content: AnyElement = if let Some(doc) = app.current_lyrics.clone() {
        if doc.lines.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(if fx { rgba(0xffffff99) } else { p.muted })
                .child("Instrumental track")
                .into_any_element()
        } else {
            render_lyrics_scroll_list(app, &doc, p, false, true, window, cx)
        }
    } else {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(if fx { rgba(0xffffff99) } else { p.muted })
                    .child(if app.lyrics_loading {
                        "Searching lyrics…"
                    } else {
                        "No lyrics yet"
                    }),
            )
            .child(
                pill_button("Search", false, p)
                    .id("insp-card-lyr-search")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.inspector_tab = crate::app::InspectorTab::Lyrics;
                        this.open_lyrics_search_drawer(cx);
                    })),
            )
            .into_any_element()
    };

    div()
        .w_full()
        .h(px(360.0))
        .rounded(px(12.0))
        .bg(card_bg)
        .border_1()
        .border_color(card_border)
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if fx { rgba(0xffffff99) } else { p.muted })
                        .child("LYRICS"),
                )
                .child(
                    div()
                        .id("insp-card-lyr-expand")
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(999.0))
                        .bg(rgba(0xffffff14))
                        .hover(|s| s.bg(rgba(0xffffff28)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fullscreen = crate::app::FullscreenMode::Lyrics;
                            cx.notify();
                        }))
                        .child(crate::icons::icon(crate::icons::MAXIMIZE, 12.0, rgb(0xffffff))),
                ),
        )
        .child(content)
        .into_any_element()
}

fn render_lyrics_scroll_list(
    app: &mut LokalApp,
    doc: &lokal_core::model::LyricsDocument,
    p: ThemePalette,
    fullscreen: bool,
    compact_card: bool,
    window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let now = Instant::now();
    let track_id = app.current_track().map(|t| t.id.clone());
    let t = app.effective_lyrics_position();
    let dur = app.effective_duration();
    let is_playing = app.snapshot.status == PlaybackStatus::Playing;
    let breaks = find_instrumental_breaks(doc, dur, app.settings.crossfade_secs as f64);
    let focused_idx = if doc.synced {
        focus_row_until_vocals_finish(&doc.lines, t, FOCUS_LEAD_S)
    } else {
        None
    };

    let scroll_handle = if fullscreen {
        app.fs_lyrics_scroll.clone()
    } else if compact_card {
        app.insp_card_lyrics_scroll.clone()
    } else {
        app.insp_lyrics_scroll.clone()
    };

    let (is_browsing, ease, prev_focused) = {
        let state = if fullscreen {
            &mut app.fs_lyrics_anim
        } else if compact_card {
            &mut app.insp_card_lyrics_anim
        } else {
            &mut app.insp_lyrics_anim
        };
        state.on_track_change(track_id.as_deref(), &scroll_handle);
        state.update_focus(focused_idx, now);
        (
            state.is_browsing(now),
            state.handover_ease(now),
            state.prev_focused_idx,
        )
    };

    let vp_h = f32::from(scroll_handle.bounds().size.height);
    let top_pad_h = if compact_card {
        28.0
    } else if vp_h > 40.0 {
        (vp_h * 0.30).clamp(48.0, 260.0)
    } else if fullscreen {
        160.0
    } else {
        104.0
    };
    let bot_pad_h = if compact_card {
        120.0
    } else if vp_h > 40.0 {
        (vp_h * 0.55).clamp(120.0, 420.0)
    } else if fullscreen {
        260.0
    } else {
        220.0
    };

    let font_base: f32 = if fullscreen {
        34.0
    } else if compact_card {
        15.0
    } else {
        20.0
    };
    let id_base = if fullscreen {
        20_000
    } else if compact_card {
        10_000
    } else {
        0
    };

    // Child 0 is the top spacer so line `0` sits at `child_idx >= 1`.
    let mut list = div()
        .id(if fullscreen {
            "fs-apple-lyrics-scroll"
        } else if compact_card {
            "insp-card-lyrics-scroll"
        } else {
            "in-apple-lyrics-scroll"
        })
        .track_scroll(&scroll_handle)
        .on_scroll(cx.listener(move |this, _: &ScrollEvent, _, cx| {
            let st = if fullscreen {
                &mut this.fs_lyrics_anim
            } else if compact_card {
                &mut this.insp_card_lyrics_anim
            } else {
                &mut this.insp_lyrics_anim
            };
            st.notify_user_scroll();
            cx.notify();
        }))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(if fullscreen { 16.0 } else { 8.0 }))
        .child(div().w_full().h(px(top_pad_h)).flex_shrink_0());

    let mut child_cursor = 1usize;
    let mut focused_child_idx: Option<usize> = None;
    let mut next_break_cursor = 0usize;

    for (idx, line) in doc.lines.iter().enumerate() {
        while let Some(br) = breaks.get(next_break_cursor) {
            if br.insert_before_idx != idx {
                break;
            }
            if t >= br.start_secs - 0.1 && t <= br.end_secs - FOCUS_LEAD_S + 0.1 {
                let frame = app.break_dots.step(
                    t as f32,
                    0.033,
                    br.start_secs as f32,
                    (br.end_secs - FOCUS_LEAD_S) as f32,
                    app.settings.performance_mode,
                );
                if frame.visible {
                    list = list.child(
                        div()
                            .py(px(8.0))
                            .px(px(12.0))
                            .child(lyric_break_dots(&frame, if fullscreen { 0.85 } else { 0.52 })),
                    );
                    child_cursor += 1;
                }
            }
            next_break_cursor += 1;
        }

        if focused_idx == Some(idx) {
            focused_child_idx = Some(child_cursor);
        }

        let is_focused = focused_idx == Some(idx);
        let was_focused = prev_focused == Some(idx);
        let alpha = interpolate_row_alpha(idx, focused_idx, prev_focused, doc.synced, is_browsing, ease);

        let target_scale = if line.is_background {
            0.78
        } else if is_focused {
            if compact_card { 1.12 } else { 1.10 }
        } else {
            1.0
        };
        let prev_scale = if line.is_background {
            0.78
        } else if was_focused {
            if compact_card { 1.12 } else { 1.10 }
        } else {
            1.0
        };
        let row_font_px = font_base * (prev_scale + (target_scale - prev_scale) * ease);

        let seek_time = line.time_secs;
        let mut row_el = div()
            .id(("apple-lyr", id_base + idx))
            .px(px(if compact_card { 4.0 } else { 12.0 }))
            .py(px(4.0))
            .rounded(px(12.0))
            .opacity(alpha)
            .when(line.is_background, |d| d.pl(px(24.0)))
            .when(seek_time.is_some(), |d| {
                d.cursor_pointer().hover(|s| s.bg(rgba(0xffffff10)))
            });

        if let Some(st) = seek_time {
            row_el = row_el.on_click(cx.listener(move |this, _, _, cx| {
                if fullscreen {
                    this.fs_lyrics_anim.clear_browsing();
                } else if compact_card {
                    this.insp_card_lyrics_anim.clear_browsing();
                } else {
                    this.insp_lyrics_anim.clear_browsing();
                }
                this.audio.seek(st);
                this.snapshot = this.audio.snapshot();
                cx.notify();
            }));
        }

        if app.settings.word_by_word_lyrics && is_focused && !line.words.is_empty() {
            let mut words_row = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_baseline()
                .gap(px(if fullscreen { 8.0 } else { 4.0 }));
            for w in &line.words {
                let wp = unit_progress(w, t);
                let lift = unit_lift(w, t) as f32;
                let word_alpha = if wp >= 0.99 {
                    1.0
                } else if wp > 0.01 {
                    0.65 + wp as f32 * 0.35
                } else {
                    0.65
                };
                let lift_px = lift * if fullscreen { 4.0 } else { 2.0 };
                words_row = words_row.child(
                    div()
                        .text_size(px(row_font_px))
                        .font_weight(if wp > 0.01 {
                            FontWeight::BOLD
                        } else {
                            FontWeight::SEMIBOLD
                        })
                        .text_color(gpui::Rgba {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: word_alpha,
                        })
                        .pb(px(lift_px))
                        .child(w.text.trim().to_string()),
                );
            }
            row_el = row_el.child(words_row);
        } else {
            row_el = row_el.child(
                div()
                    .text_size(px(row_font_px))
                    .font_weight(if is_focused || line.is_background {
                        FontWeight::BOLD
                    } else {
                        FontWeight::SEMIBOLD
                    })
                    .text_color(if is_focused || fullscreen || !p.is_light {
                        rgb(0xffffff)
                    } else {
                        p.text
                    })
                    .child(line.text.clone()),
            );
        }

        list = list.child(row_el);
        child_cursor += 1;
    }

    if let Some(br) = breaks.last() {
        if br.outro && t >= br.start_secs - 0.1 && t <= br.end_secs - 0.05 {
            let frame = app.break_dots.step(
                t as f32,
                0.033,
                br.start_secs as f32,
                br.end_secs as f32,
                app.settings.performance_mode,
            );
            if frame.visible {
                list = list.child(
                    div()
                        .py(px(8.0))
                        .px(px(12.0))
                        .child(lyric_break_dots(&frame, if fullscreen { 0.85 } else { 0.52 })),
                );
            }
        }
    }

    // Bottom spacer keeps final lines scrollable up to the 32% anchor
    list = list.child(div().w_full().h(px(bot_pad_h)).flex_shrink_0());

    let still_scrolling = {
        let state = if fullscreen {
            &mut app.fs_lyrics_anim
        } else if compact_card {
            &mut app.insp_card_lyrics_anim
        } else {
            &mut app.insp_lyrics_anim
        };
        step_smooth_scroll(state, &scroll_handle, focused_child_idx, now, is_browsing)
    };

    let needs_word_raf = is_playing && app.settings.word_by_word_lyrics && doc.word_synced;
    let needs_handover_raf = ease < 0.999;
    if still_scrolling || needs_handover_raf || needs_word_raf {
        window.request_animation_frame();
    }

    list.into_any_element()
}

fn render_source_picker_popover(
    app: &LokalApp,
    p: ThemePalette,
    fullscreen: bool,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let id_off = if fullscreen { 100 } else { 0 };
    let mut menu = div()
        .id(if fullscreen { "fs-lyr-src-menu" } else { "in-lyr-src-menu" })
        .absolute()
        .top(px(32.0))
        .right(px(0.0))
        .w(px(240.0))
        .p(px(8.0))
        .rounded(px(12.0))
        .bg(if p.is_light { p.surface } else { rgba(0x141418f2) })
        .border_1()
        .border_color(rgba(0xffffff24))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

    for (i, prov) in LyricsProvider::ALL.iter().enumerate() {
        let prov_val = *prov;
        let active = app.lyrics_provider == prov_val;
        menu = menu.child(
            div()
                .id(("lyr-menu-prov", id_off + i))
                .px(px(8.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(if active { p.accent_dim } else { rgba(0x00000000) })
                .hover(|s| s.bg(rgba(0xffffff18)))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.lyrics_source_menu_open = false;
                    this.request_online_lyrics(prov_val, cx);
                }))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(if active { FontWeight::BOLD } else { FontWeight::MEDIUM })
                        .text_color(if active { p.accent } else { p.text })
                        .child(prov_val.label()),
                )
                .when(active, |d| {
                    d.child(crate::icons::icon(crate::icons::CHECK, 12.0, p.accent))
                }),
        );
    }

    menu = menu
        .child(div().h(px(1.0)).my(px(4.0)).bg(rgba(0xffffff1a)))
        .child(
            div()
                .id(("lyr-menu-search-all", id_off))
                .px(px(8.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .hover(|s| s.bg(rgba(0xffffff18)))
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(p.text)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.lyrics_source_menu_open = false;
                    this.clear_current_lyrics_cache(cx);
                }))
                .child("Search all sources again"),
        )
        .child(
            div()
                .id(("lyr-menu-manual-search", id_off))
                .px(px(8.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .hover(|s| s.bg(rgba(0xffffff18)))
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(p.text)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.lyrics_source_menu_open = false;
                    this.open_lyrics_search_drawer(cx);
                }))
                .child("Search manually (LRCLIB)…"),
        )
        .child(
            div()
                .id(("lyr-menu-import", id_off))
                .px(px(8.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .hover(|s| s.bg(rgba(0xffffff18)))
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(p.text)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.lyrics_source_menu_open = false;
                    this.import_lyrics_file(cx);
                }))
                .child("Import .lrc / .ttml…"),
        )
        .child(
            div()
                .id(("lyr-menu-wbw", id_off))
                .px(px(8.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .hover(|s| s.bg(rgba(0xffffff18)))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.word_by_word_lyrics = !this.settings.word_by_word_lyrics;
                    this.save_settings();
                    cx.notify();
                }))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .child("Word-by-Word highlight"),
                )
                .when(app.settings.word_by_word_lyrics, |d| {
                    d.child(crate::icons::icon(crate::icons::CHECK, 12.0, p.accent))
                }),
        );

    menu.into_any_element()
}

pub fn render_lyrics_search_drawer(
    app: &LokalApp,
    p: ThemePalette,
    fullscreen: bool,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let title_active = app.input_target == TextInputTarget::LyricsSearchTitle;
    let artist_active = app.input_target == TextInputTarget::LyricsSearchArtist;
    let title_disp = if app.lyrics_search_title.is_empty() {
        if title_active { "Track title…|".into() } else { "Track title…".into() }
    } else if title_active {
        format!("{}|", app.lyrics_search_title)
    } else {
        app.lyrics_search_title.clone()
    };
    let artist_disp = if app.lyrics_search_artist.is_empty() {
        if artist_active { "Artist…|".into() } else { "Artist…".into() }
    } else if artist_active {
        format!("{}|", app.lyrics_search_artist)
    } else {
        app.lyrics_search_artist.clone()
    };

    let mut results_list = div()
        .id(if fullscreen { "fs-lrclib-results" } else { "in-lrclib-results" })
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(8.0));

    if app.lyrics_search_loading {
        results_list = results_list.child(
            div()
                .py(px(24.0))
                .text_size(px(13.0))
                .text_color(rgba(0xffffff99))
                .child("Searching LRCLIB…"),
        );
    } else if app.lyrics_search_results.is_empty() {
        results_list = results_list.child(
            div()
                .py(px(24.0))
                .text_size(px(13.0))
                .text_color(rgba(0xffffff88))
                .child("No matches yet. Adjust title or artist and press Search."),
        );
    } else {
        for (idx, cand) in app.lyrics_search_results.iter().enumerate() {
            let has_synced = cand.synced_lyrics.is_some();
            let cand_clone = cand.clone();
            let dur_txt = lokal_core::model::format_duration(cand.duration_secs);
            results_list = results_list.child(
                div()
                    .id(("lrclib-cand", idx + if fullscreen { 1000 } else { 0 }))
                    .p(px(12.0))
                    .rounded(px(12.0))
                    .bg(rgba(0xffffff10))
                    .border_1()
                    .border_color(rgba(0xffffff18))
                    .hover(|s| s.bg(rgba(0xffffff1e)).border_color(p.accent))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_lrclib_candidate(&cand_clone, cx);
                    }))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xffffff))
                                    .truncate()
                                    .child(cand.track_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgba(0xffffffaa))
                                    .truncate()
                                    .child(format!("{} · {} · {dur_txt}", cand.artist_name, cand.album_name)),
                            ),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(999.0))
                            .bg(if has_synced { p.accent_dim } else { rgba(0xffffff18) })
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if has_synced { p.accent } else { rgba(0xffffffcc) })
                            .child(if has_synced { "SYNCED" } else { "PLAIN" }),
                    ),
            );
        }
    }

    div()
        .flex_1()
        .min_h_0()
        .p(px(16.0))
        .rounded(px(16.0))
        .bg(rgba(0x0d0d12dd))
        .border_1()
        .border_color(rgba(0xffffff1c))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .child("Search LRCLIB Manually"),
                )
                .child(
                    div()
                        .id(if fullscreen { "fs-lrclib-close" } else { "in-lrclib-close" })
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff16))
                        .hover(|s| s.bg(rgba(0xffffff28)))
                        .text_size(px(11.0))
                        .text_color(rgb(0xffffff))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.lyrics_search_open = false;
                            cx.notify();
                        }))
                        .child("Close"),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .child(
                    div()
                        .id(if fullscreen { "fs-lrclib-title" } else { "in-lrclib-title" })
                        .flex_1()
                        .min_w_0()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff12))
                        .border_1()
                        .border_color(if title_active { p.accent } else { rgba(0xffffff1e) })
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.input_target = TextInputTarget::LyricsSearchTitle;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
                        .text_size(px(12.0))
                        .text_color(rgb(0xffffff))
                        .truncate()
                        .child(title_disp),
                )
                .child(
                    div()
                        .id(if fullscreen { "fs-lrclib-artist" } else { "in-lrclib-artist" })
                        .flex_1()
                        .min_w_0()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff12))
                        .border_1()
                        .border_color(if artist_active { p.accent } else { rgba(0xffffff1e) })
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.input_target = TextInputTarget::LyricsSearchArtist;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
                        .text_size(px(12.0))
                        .text_color(rgb(0xffffff))
                        .truncate()
                        .child(artist_disp),
                )
                .child(
                    pill_button("Search", true, p)
                        .id(if fullscreen { "fs-lrclib-submit" } else { "in-lrclib-submit" })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.run_lyrics_search(cx);
                        })),
                ),
        )
        .child(results_list)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchored_offset_places_focused_row_at_32_percent_and_clamps() {
        // Viewport 0..500 -> 32% anchor at Y=160. Unshifted row at Y=300..340 (center 320).
        // Needs offset.y = 160 - 320 = -160 so painted center lands at 160.
        let y = compute_anchored_offset_y(0.0, 500.0, 300.0, 40.0, 600.0, 0.32);
        assert!((y - (-160.0)).abs() < 0.01);

        // Near top: cannot scroll past 0.0
        let top = compute_anchored_offset_y(0.0, 500.0, 10.0, 40.0, 600.0, 0.32);
        assert_eq!(top, 0.0);

        // Near bottom: cannot scroll past -max_offset_y
        let bot = compute_anchored_offset_y(0.0, 500.0, 900.0, 40.0, 600.0, 0.32);
        assert_eq!(bot, -600.0);
    }

    #[test]
    fn handover_alpha_and_browsing_behave_smoothly() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.8);

        let a_mid = interpolate_row_alpha(2, Some(2), Some(1), true, false, 0.5);
        assert!(a_mid > 0.5 && a_mid < 1.0);

        // While browsing, unfocused lines brighten to 0.82
        assert!((row_alpha_for(8, Some(1), true, true) - 0.82).abs() < 0.001);
        assert!((row_alpha_for(1, Some(1), true, true) - 1.0).abs() < 0.001);
    }
}
