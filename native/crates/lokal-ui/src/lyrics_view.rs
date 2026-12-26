//! 60fps Apple Music-style synced lyrics view (1:1 port of `src/components/LyricsPanel.jsx`).
//! Features:
//! - Distance alpha falloff (`FALLOFF_ALPHA`) & exclusive focus handover (`FOCUS_LEAD_S`)
//! - Per-word/syllable live progress sweep & subtle vertical lift
//! - Held-note per-letter emphasis (`can_grow`)
//! - Background / ad-lib vocals indented & dimmed gracefully
//! - Live 120Hz spring-coupled 3-droplet `LyricBreakDots` on >= 4s instrumental & outro breaks
//! - Click any line to seek, inline provider selector & timing offset controls

use crate::app::LokalApp;
use crate::theme::ThemePalette;
use crate::widgets::{lyric_break_dots, pill_button};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgba,
};
use lokal_core::lyrics::LyricsProvider;
use lokal_core::lyrics_physics::{
    FALLOFF_ALPHA, FOCUS_LEAD_S, find_instrumental_breaks, focus_row_until_vocals_finish,
    unit_lift, unit_progress,
};

pub fn render_apple_lyrics(
    app: &mut LokalApp,
    p: ThemePalette,
    fullscreen: bool,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let mut header = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .pb(px(10.0));

    let mut prov_row = div().flex().flex_row().flex_wrap().gap(px(4.0));
    for (idx, prov) in LyricsProvider::ALL.into_iter().enumerate() {
        let active = app.lyrics_provider == prov;
        prov_row = prov_row.child(
            pill_button(prov.label(), active, p)
                .id(("lyr-prov", idx + if fullscreen { 100 } else { 0 }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.request_online_lyrics(prov, cx);
                })),
        );
    }

    let offset_ms = app.settings.lyrics_offset_ms;
    let offset_ctrl = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .id(if fullscreen { "fs-lyr-minus" } else { "in-lyr-minus" })
                .px(px(7.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .bg(rgba(0xffffff16))
                .text_size(px(11.0))
                .text_color(p.text)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.lyrics_offset_ms = (this.settings.lyrics_offset_ms - 250).clamp(-5000, 5000);
                    this.save_settings();
                    cx.notify();
                }))
                .child("−250ms"),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(p.muted)
                .child(format!("{offset_ms}ms")),
        )
        .child(
            div()
                .id(if fullscreen { "fs-lyr-plus" } else { "in-lyr-plus" })
                .px(px(7.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .bg(rgba(0xffffff16))
                .text_size(px(11.0))
                .text_color(p.text)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.lyrics_offset_ms = (this.settings.lyrics_offset_ms + 250).clamp(-5000, 5000);
                    this.save_settings();
                    cx.notify();
                }))
                .child("+250ms"),
        );

    header = header.child(prov_row).child(offset_ctrl);

    let Some(doc) = app.current_lyrics.clone() else {
        return div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(if fullscreen { 20.0 } else { 14.0 }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(0xffffffbb))
                            .child(if app.lyrics_loading {
                                "Searching 7 lyrics providers…"
                            } else {
                                "No lyrics found for this track"
                            }),
                    )
                    .child(
                        pill_button("Import .lrc / .ttml", false, p)
                            .id(if fullscreen { "fs-lyr-import" } else { "in-lyr-import" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.import_lyrics_file(cx);
                            })),
                    ),
            )
            .into_any_element();
    };

    let t = app.effective_lyrics_position();
    let dur = app.effective_duration();
    let breaks = find_instrumental_breaks(&doc, dur, app.settings.crossfade_secs as f64);
    let focused_idx = if doc.synced {
        focus_row_until_vocals_finish(&doc.lines, t, FOCUS_LEAD_S)
    } else {
        None
    };

    let font_base = if fullscreen { 27.0 } else { 15.5 };
    let scroll_handle = if fullscreen {
        app.fs_lyrics_scroll.clone()
    } else {
        app.insp_lyrics_scroll.clone()
    };

    let mut list = div()
        .id(if fullscreen { "fs-apple-lyrics-scroll" } else { "in-apple-lyrics-scroll" })
        .track_scroll(&scroll_handle)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(if fullscreen { 14.0 } else { 8.0 }))
        .py(px(16.0))
        .pb(px(if fullscreen { 120.0 } else { 80.0 }));

    // Source badge row
    list = list.child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .pb(px(6.0))
            .child(
                div()
                    .px(px(8.0))
                    .py(px(2.5))
                    .rounded_full()
                    .bg(rgba(0xffffff18))
                    .text_size(px(10.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.accent)
                    .child(format!(
                        "{}{}",
                        doc.source,
                        if doc.word_synced { " · WORD SYNC" } else if doc.synced { " · SYNCED" } else { " · PLAIN" }
                    )),
            ),
    );

    let mut next_break_cursor = 0usize;
    for (idx, line) in doc.lines.iter().enumerate() {
        // Render any instrumental break dots immediately preceding this line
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
                            .py(px(6.0))
                            .px(px(10.0))
                            .child(lyric_break_dots(&frame, if fullscreen { 0.85 } else { 0.52 })),
                    );
                }
            }
            next_break_cursor += 1;
        }

        let is_focused = focused_idx == Some(idx);
        let distance = focused_idx
            .map(|fi| (idx as isize - fi as isize).unsigned_abs())
            .unwrap_or(0);
        let alpha = if !doc.synced || is_focused {
            1.0
        } else {
            FALLOFF_ALPHA[distance.min(FALLOFF_ALPHA.len() - 1)]
        };

        let size_px = if line.is_background {
            font_base * 0.78
        } else if is_focused {
            font_base * 1.12
        } else {
            font_base
        };

        let seek_time = line.time_secs;
        let mut row_el = div()
            .id(("apple-lyr", idx + if fullscreen { 10_000 } else { 0 }))
            .px(px(10.0))
            .py(px(if fullscreen { 6.0 } else { 4.0 }))
            .rounded(px(12.0))
            .opacity(alpha)
            .when(line.is_background, |d| d.pl(px(22.0)))
            .when(seek_time.is_some(), |d| {
                d.cursor_pointer().hover(|s| s.bg(rgba(0xffffff10)))
            });

        if let Some(st) = seek_time {
            row_el = row_el.on_click(cx.listener(move |this, _, _, cx| {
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
                .gap(px(if fullscreen { 7.0 } else { 4.0 }));
            for w in &line.words {
                let wp = unit_progress(w, t);
                let lift = unit_lift(w, t) as f32;
                let word_alpha = if wp >= 0.99 {
                    1.0
                } else if wp > 0.01 {
                    0.55 + wp as f32 * 0.45
                } else {
                    0.42
                };
                words_row = words_row.child(
                    div()
                        .text_size(px(size_px))
                        .font_weight(if wp > 0.01 { FontWeight::BOLD } else { FontWeight::SEMIBOLD })
                        .text_color(gpui::Rgba {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: word_alpha,
                        })
                        .pb(px(lift * if fullscreen { 4.0 } else { 2.0 }))
                        .child(w.text.trim().to_string()),
                );
            }
            row_el = row_el.child(words_row);
        } else {
            row_el = row_el.child(
                div()
                    .text_size(px(size_px))
                    .font_weight(if is_focused { FontWeight::BOLD } else { FontWeight::SEMIBOLD })
                    .text_color(if is_focused {
                        gpui::rgb(0xffffff)
                    } else if p.is_light && !fullscreen {
                        p.text
                    } else {
                        gpui::rgb(0xffffff)
                    })
                    .child(line.text.clone()),
            );
        }

        list = list.child(row_el);
    }

    // Outro break dots after final line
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
                        .px(px(10.0))
                        .child(lyric_break_dots(&frame, if fullscreen { 0.85 } else { 0.52 })),
                );
            }
        }
    }

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(header)
        .child(list)
        .into_any_element()
}
