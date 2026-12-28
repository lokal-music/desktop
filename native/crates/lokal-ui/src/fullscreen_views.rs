//! 1:1 Electron Fullscreen Player (`FullscreenPlayer.jsx`), Fullscreen Lyrics
//! (`LyricsFullscreen.jsx`), and synced muted `MusicVideoPlayer` overlay.

use crate::app::{
    FullscreenMode, FullscreenSplitPanel, LokalApp, NavPage, VideoLyricsMode,
};
use crate::icons;
use crate::theme::{ThemePalette, fullscreen_backdrop};
use crate::wave3_pages;
use crate::widgets::{artwork_box_with_source, bounds_tracker, pill_button};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement, ScrollEvent,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px, rgb, rgba,
};
use lokal_core::lyrics::active_line_index;
use lokal_core::model::{PlaybackStatus, RepeatMode, format_duration};
use std::time::Instant;

pub fn render_music_video_overlay(
    app: &mut LokalApp,
    window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let p = app.palette();
    app.video_decoder.drain_dropped_images(window);
    let is_playing = app.snapshot.status == PlaybackStatus::Playing;
    let dur = app.effective_duration();
    let pos = app.snapshot.position_secs.min(dur.max(0.0));
    let progress = if dur > 0.01 {
        (pos / dur).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };

    let (title, artist, is_local, downloading, loading, err_msg, offset_secs, height_lbl) =
        if let Some(ref v) = app.active_video {
            (
                v.meta.title.clone(),
                v.meta.artist.clone(),
                v.is_local,
                v.downloading,
                v.loading,
                v.error.clone().or_else(|| app.video_decoder.last_error()),
                v.user_offset_secs,
                v.meta.video_height.unwrap_or(1080),
            )
        } else {
            (
                "Music Video".into(),
                String::new(),
                false,
                false,
                true,
                None,
                0.0,
                1080,
            )
        };

    let frame = app.video_decoder.current_frame();
    let has_frame = frame.is_some();
    let active_subtitle = app.current_lyrics.as_ref().and_then(|doc| {
        let idx = active_line_index(doc, app.effective_lyrics_position())?;
        doc.lines.get(idx).map(|l| l.text.clone())
    });
    let lyrics_mode = app.video_lyrics_mode;
    let show_chrome = app.video_controls_hovered || !is_playing || loading || err_msg.is_some();

    let stage_left = div()
        .relative()
        .flex_1()
        .h_full()
        .min_w_0()
        .bg(rgb(0x050508))
        .flex()
        .items_center()
        .justify_center()
        .when_some(frame, |d, img_frame| {
            d.child(
                img(img_frame)
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
        })
        .when(!has_frame, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(12.0))
                    .when_some(err_msg.clone(), |col, msg| {
                        col.child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xffffff))
                                .child("Could not load music video"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgba(0xffffff99))
                                .child(msg),
                        )
                        .child(
                            pill_button("Close Video", true, p)
                                .id("mv-err-close")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_music_video(cx);
                                })),
                        )
                    })
                    .when(err_msg.is_none(), |col| {
                        col.child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgba(0xffffffcc))
                                .child(if loading {
                                    "Finding & buffering official music video…"
                                } else {
                                    "Starting muted video stream…"
                                }),
                        )
                    }),
            )
        })
        .when(lyrics_mode == VideoLyricsMode::Subtitles, |d| {
            d.when_some(active_subtitle, |d2, line| {
                d2.child(
                    div()
                        .absolute()
                        .bottom(px(112.0))
                        .left(px(32.0))
                        .right(px(32.0))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .max_w(px(820.0))
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(12.0))
                                .bg(rgba(0x000000a8))
                                .text_size(px(18.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .child(line),
                        ),
                )
            })
        });

    let top_bar = div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .px(px(24.0))
        .py(px(16.0))
        .bg(gpui::linear_gradient(
            180.0,
            gpui::linear_color_stop(rgba(0x000000cc), 0.0),
            gpui::linear_color_stop(rgba(0x00000000), 1.0),
        ))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .min_w_0()
                .child(
                    div()
                        .id("mv-close-btn")
                        .w(px(36.0))
                        .h(px(36.0))
                        .rounded(px(999.0))
                        .bg(rgba(0x00000088))
                        .border_1()
                        .border_color(rgba(0xffffff28))
                        .hover(|s| s.bg(rgba(0xffffff28)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.close_music_video(cx)))
                        .child(icons::icon(icons::CLOSE, 15.0, rgb(0xffffff))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgba(0xffffffbb))
                                .truncate()
                                .child(artist),
                        ),
                )
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(999.0))
                        .bg(rgba(0xffffff1a))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if is_local { p.accent } else { rgb(0xffffff) })
                        .child(if is_local {
                            format!("{height_lbl}p LOCAL")
                        } else {
                            "STREAM".into()
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(999.0))
                        .bg(rgba(0x00000088))
                        .border_1()
                        .border_color(rgba(0xffffff22))
                        .child(
                            div()
                                .id("mv-off-minus")
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(8.0))
                                .hover(|s| s.bg(rgba(0xffffff22)))
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .text_color(rgb(0xffffff))
                                .on_click(cx.listener(|this, _, _, cx| this.adjust_video_offset(-0.1, cx)))
                                .child("−0.1s"),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgba(0xffffffcc))
                                .child(format!("{offset_secs:+.1}s")),
                        )
                        .child(
                            div()
                                .id("mv-off-plus")
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(8.0))
                                .hover(|s| s.bg(rgba(0xffffff22)))
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .text_color(rgb(0xffffff))
                                .on_click(cx.listener(|this, _, _, cx| this.adjust_video_offset(0.1, cx)))
                                .child("+0.1s"),
                        ),
                )
                .child(
                    pill_button(
                        match lyrics_mode {
                            VideoLyricsMode::Off => "Lyrics: Off",
                            VideoLyricsMode::Subtitles => "Subtitles",
                            VideoLyricsMode::SidePanel => "Side Lyrics",
                        },
                        lyrics_mode != VideoLyricsMode::Off,
                        p,
                    )
                    .id("mv-lyrics-mode-btn")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.video_lyrics_mode = match this.video_lyrics_mode {
                            VideoLyricsMode::Off => VideoLyricsMode::Subtitles,
                            VideoLyricsMode::Subtitles => VideoLyricsMode::SidePanel,
                            VideoLyricsMode::SidePanel => VideoLyricsMode::Off,
                        };
                        cx.notify();
                    })),
                )
                .when(!is_local && !loading && err_msg.is_none(), |d| {
                    d.child(
                        pill_button(if downloading { "Downloading…" } else { "Download" }, false, p)
                            .id("mv-download-btn")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.download_active_video(cx);
                            })),
                    )
                }),
        );

    let bottom_bar = div()
        .absolute()
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .px(px(32.0))
        .py(px(24.0))
        .bg(gpui::linear_gradient(
            0.0,
            gpui::linear_color_stop(rgba(0x000000cc), 0.0),
            gpui::linear_color_stop(rgba(0x00000000), 1.0),
        ))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .max_w(px(760.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgba(0xffffffcc))
                        .child(format_duration(pos)),
                )
                .child(
                    div()
                        .id("mv-seek-bar")
                        .relative()
                        .flex_1()
                        .h(px(18.0))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                this.dragging_seek = Some(true);
                                this.seek_from_click(true, ev.position.x, cx);
                            }),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded(px(999.0))
                                .bg(rgba(0xffffff30))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(progress))
                                        .rounded(px(999.0))
                                        .bg(p.accent),
                                ),
                        )
                        .child(bounds_tracker(app.fs_seek_bounds.clone())),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgba(0xffffffcc))
                        .child(format_duration(dur)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(24.0))
                .child(
                    div()
                        .id("mv-prev")
                        .w(px(40.0))
                        .h(px(40.0))
                        .rounded(px(999.0))
                        .hover(|s| s.bg(rgba(0xffffff22)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.play_previous(cx)))
                        .child(icons::icon(icons::SKIP_BACK, 20.0, rgb(0xffffff))),
                )
                .child(
                    div()
                        .id("mv-play")
                        .w(px(48.0))
                        .h(px(48.0))
                        .rounded(px(999.0))
                        .bg(rgb(0xffffff))
                        .hover(|s| s.opacity(0.9))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_play_pause(cx)))
                        .child(icons::icon(
                            if is_playing { icons::PAUSE } else { icons::PLAY },
                            20.0,
                            rgb(0x000000),
                        )),
                )
                .child(
                    div()
                        .id("mv-next")
                        .w(px(40.0))
                        .h(px(40.0))
                        .rounded(px(999.0))
                        .hover(|s| s.bg(rgba(0xffffff22)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.play_next(true, cx)))
                        .child(icons::icon(icons::SKIP_FORWARD, 20.0, rgb(0xffffff))),
                ),
        );

    let main_area = div()
        .relative()
        .flex_1()
        .h_full()
        .min_w_0()
        .child(stage_left)
        .when(show_chrome, |d| d.child(top_bar).child(bottom_bar));

    div()
        .id("lokal-music-video-overlay")
        .track_focus(&app.focus_handle)
        .on_key_down(cx.listener(LokalApp::handle_key_down))
        .on_hover(cx.listener(|this, hovered, _, cx| {
            this.video_controls_hovered = *hovered;
            cx.notify();
        }))
        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
            if !this.video_controls_hovered {
                this.video_controls_hovered = true;
                cx.notify();
            }
            if let Some(is_fs) = this.dragging_seek {
                if ev.pressed_button == Some(MouseButton::Left) {
                    this.seek_from_click(is_fs, ev.position.x, cx);
                } else {
                    this.dragging_seek = None;
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _ev: &MouseUpEvent, _, _| {
                this.dragging_seek = None;
            }),
        )
        .size_full()
        .bg(rgb(0x050508))
        .flex()
        .flex_row()
        .child(main_area)
        .when(lyrics_mode == VideoLyricsMode::SidePanel, |root| {
            root.child(
                div()
                    .w(px(360.0))
                    .h_full()
                    .bg(rgba(0x0d0d12f2))
                    .border_l_1()
                    .border_color(rgba(0xffffff18))
                    .p(px(16.0))
                    .flex()
                    .flex_col()
                    .child(crate::lyrics_view::render_apple_lyrics(app, p, false, window, cx)),
            )
        })
        .into_any_element()
}

fn render_fullscreen_split_queue(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let items = app.queue.active_items().to_vec();
    let cur_pos = app.queue.cursor();
    let mut list = div()
        .id("fs-split-queue-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(4.0));

    for (pos, &t_idx) in items.iter().enumerate() {
        let Some(tr) = app.library.tracks.get(t_idx) else {
            continue;
        };
        let is_cur = cur_pos == Some(pos);
        list = list.child(
            div()
                .id(("fs-q-row", pos))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(12.0))
                .bg(if is_cur { rgba(0xffffff1e) } else { rgba(0x00000000) })
                .hover(|s| s.bg(rgba(0xffffff14)))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.queue.jump_to_index(pos);
                    this.start_track_index(t_idx, cx);
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(artwork_box_with_source(
                    tr.artwork_path.as_deref(),
                    Some(tr.file_path.as_str()),
                    40.0,
                    8.0,
                    app.current_dominant,
                    p,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(if is_cur { FontWeight::BOLD } else { FontWeight::MEDIUM })
                                .text_color(if is_cur { p.accent } else { rgb(0xffffff) })
                                .truncate()
                                .child(tr.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgba(0xffffff99))
                                .truncate()
                                .child(tr.artist.clone()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgba(0xffffff88))
                        .child(format_duration(tr.duration_secs)),
                ),
        );
    }

    div()
        .flex_1()
        .h_full()
        .min_h_0()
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
                        .child(format!("Playing Next ({})", items.len())),
                )
                .child(
                    div()
                        .id("fs-q-clear")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff14))
                        .hover(|s| s.bg(rgba(0xffffff24)))
                        .text_size(px(11.0))
                        .text_color(rgba(0xffffffcc))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.queue.clear();
                            cx.notify();
                        }))
                        .child("Clear"),
                ),
        )
        .child(list)
        .into_any_element()
}

pub fn render_fullscreen(
    app: &mut LokalApp,
    window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let p = app.palette();
    let mode = app.fullscreen;
    let is_playing = app.snapshot.status == PlaybackStatus::Playing;
    let is_live = app.active_station.is_some();
    let dur = app.effective_duration();
    let pos = if is_live {
        app.snapshot.position_secs
    } else {
        app.snapshot.position_secs.min(dur.max(0.0))
    };
    let progress = if is_live {
        1.0
    } else if dur > 0.01 {
        (pos / dur).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };

    let (track_idx_opt, track_key, title, artist, album, art, audio_path, is_liked, quality_lbl, has_local_mv) =
        if let Some(ref st) = app.active_station {
            let live = app.radio_now_playing.get(&st.id);
            let t = live
                .map(|n| n.title.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or(st.name.as_str())
                .to_string();
            let a = match live.map(|n| n.artist.trim()).filter(|s| !s.is_empty()) {
                Some(art_name) => format!("{art_name} · {}", st.name),
                None => format!("LIVE RADIO · {}", st.country),
            };
            let cov = live
                .and_then(|n| n.cover_url.clone())
                .or_else(|| st.favicon.clone());
            (
                None,
                format!("station:{}", st.id),
                t,
                a,
                st.tags.clone(),
                cov,
                None,
                false,
                format!("{} · {} kbps", st.codec, st.bitrate),
                false,
            )
        } else if let Some(t) = app.current_track() {
            let local_mv = app.match_downloaded_video_for_track(t).is_some();
            (
                app.current_track_index,
                t.id.clone(),
                t.title.clone(),
                t.artist.clone(),
                t.album.clone(),
                t.artwork_path.clone(),
                Some(t.file_path.clone()),
                t.liked,
                format!("{} · {}", t.quality_tier.label(), t.format_summary()),
                local_mv,
            )
        } else {
            (
                None,
                "none".into(),
                "No Track Playing".into(),
                "Select a song from Library".into(),
                String::new(),
                None,
                None,
                false,
                String::new(),
                false,
            )
        };

    let cur_album_idx = if !album.is_empty() {
        app.library.albums.iter().position(|a| a.name == album)
    } else {
        None
    };
    let cur_artist_idx = if !artist.is_empty() {
        app.library.artists.iter().position(|a| a.name == artist)
    } else {
        None
    };

    crate::backdrop::drain_dropped_images(window);
    crate::artwork_cache::drain_dropped_images(window);
    app.milkdrop_engine.drain_dropped_images(window);

    let milkdrop_active =
        mode == FullscreenMode::Visualizer && app.visualizer_style == crate::app::VisualizerStyle::MilkDrop;
    let milkdrop_frame = if milkdrop_active {
        if app.current_track_index != app.milkdrop_last_track_idx {
            if app.milkdrop_last_track_idx.is_some() {
                app.milkdrop_engine.random_preset(2.5);
            }
            app.milkdrop_last_track_idx = app.current_track_index;
        }
        app.milkdrop_engine.step_and_render(
            &app.snapshot.spectrum,
            &app.snapshot.waveform,
            is_playing,
        )
    } else {
        None
    };

    let backdrop_assets = if !milkdrop_active && (art.is_some() || audio_path.is_some()) {
        crate::backdrop::get_or_request(&track_key, art.as_deref(), audio_path.as_deref(), app.current_dominant)
    } else {
        None
    };

    let vp = window.viewport_size();
    let vw = f32::from(vp.width);
    let vh = f32::from(vp.height);
    let split = app.fs_split_panel;
    let show_cover_overlay =
        app.fs_cover_hovered || app.fs_playlist_picker_open || !is_playing || app.like_burst_at.is_some();
    let max_vol = app.settings.max_volume();
    let vol_ratio = if app.snapshot.muted {
        0.0
    } else {
        (app.snapshot.volume / max_vol).clamp(0.0, 1.0)
    };
    let shuffle_on = app.queue.shuffle;
    let repeat_mode = app.queue.repeat;

    let chrome_visible = app.fullscreen_chrome_visible() || mode == FullscreenMode::Lyrics || show_cover_overlay;

    // 1. Dedicated Fullscreen Lyrics View (1:1 Electron `LyricsFullscreen.jsx`)
    if mode == FullscreenMode::Lyrics {
        let header = div()
            .w_full()
            .max_w(px(1080.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .pb(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .min_w_0()
                    .child(
                        div()
                            .id("fs-lyr-thumb-back")
                            .w(px(40.0))
                            .h(px(40.0))
                            .rounded(px(8.0))
                            .overflow_hidden()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fullscreen = FullscreenMode::Player;
                                cx.notify();
                            }))
                            .child(artwork_box_with_source(
                                art.as_deref(),
                                audio_path.as_deref(),
                                40.0,
                                8.0,
                                app.current_dominant,
                                p,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xffffff))
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgba(0xffffffaa))
                                    .truncate()
                                    .child(artist),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        pill_button("Player", false, p)
                            .id("fs-lyr-to-player")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fullscreen = FullscreenMode::Player;
                                cx.notify();
                            })),
                    )
                    .child(
                        pill_button("Search", app.lyrics_search_open, p)
                            .id("fs-lyr-hdr-search")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.lyrics_search_open {
                                    this.lyrics_search_open = false;
                                    cx.notify();
                                } else {
                                    this.open_lyrics_search_drawer(cx);
                                }
                            })),
                    )
                    .child(
                        pill_button("Import", false, p)
                            .id("fs-lyr-hdr-import")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.import_lyrics_file(cx);
                            })),
                    )
                    .child(
                        pill_button("Clear Cache", false, p)
                            .id("fs-lyr-hdr-clear")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clear_current_lyrics_cache(cx);
                            })),
                    )
                    .child(
                        div()
                            .id("fs-lyr-hdr-close")
                            .w(px(34.0))
                            .h(px(34.0))
                            .rounded(px(999.0))
                            .bg(rgba(0xffffff1a))
                            .hover(|s| s.bg(rgba(0xffffff2c)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fullscreen = FullscreenMode::None;
                                cx.notify();
                            }))
                            .child(icons::icon(icons::CLOSE, 15.0, rgb(0xffffff))),
                    ),
            );

        return div()
            .id("lokal-fullscreen-lyrics")
            .relative()
            .track_focus(&app.focus_handle)
            .on_key_down(cx.listener(LokalApp::handle_key_down))
            .size_full()
            .font_family(crate::theme::FONT_UI)
            .bg(fullscreen_backdrop(app.displayed_dominant))
            .when_some(backdrop_assets, |root, assets| {
                root.child(
                    img(assets.mesh.clone())
                        .absolute()
                        .inset_0()
                        .w_full()
                        .h_full()
                        .object_fit(ObjectFit::Fill),
                )
                .child(div().absolute().inset_0().bg(rgba(0x00000084)))
            })
            .px(px(32.0))
            .py(px(24.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.0))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .max_w(px(900.0))
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(crate::lyrics_view::render_apple_lyrics(app, p, true, window, cx)),
            )
            .into_any_element();
    }

    let cover_size = if split == FullscreenSplitPanel::None {
        (vh - 232.0).min(vw - 128.0).clamp(360.0, 620.0)
    } else {
        (vh - 248.0).min(vw * 0.44).clamp(280.0, 480.0)
    };

    let mut playlist_picker = div()
        .id("fs-pl-picker")
        .absolute()
        .top(px(72.0))
        .left(px(16.0))
        .w(px(220.0))
        .max_h(px(240.0))
        .overflow_y_scroll()
        .p(px(8.0))
        .rounded(px(12.0))
        .bg(rgba(0x101016ee))
        .border_1()
        .border_color(rgba(0xffffff28))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    for (pi, pl) in app.playlists.iter().enumerate() {
        let pl_id = pl.id.clone();
        let pl_name = pl.name.clone();
        playlist_picker = playlist_picker.child(
            div()
                .id(("fs-pl-opt", pi))
                .px(px(8.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .hover(|s| s.bg(rgba(0xffffff1a)))
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(rgb(0xffffff))
                .truncate()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.add_current_track_to_playlist(&pl_id, cx);
                    this.fs_playlist_picker_open = false;
                    cx.notify();
                }))
                .child(pl_name),
        );
    }

    let cover_card = div()
        .id("fs-cover-wrap")
        .relative()
        .w(px(cover_size))
        .h(px(cover_size))
        .rounded(px(16.0))
        .overflow_hidden()
        .cursor_pointer()
        .on_hover(cx.listener(|this, hovered, _, cx| {
            this.fs_cover_hovered = *hovered;
            cx.notify();
        }))
        .on_click(cx.listener(|this, _, _, cx| {
            this.fs_cover_click(cx);
        }))
        .child(artwork_box_with_source(
            art.as_deref(),
            audio_path.as_deref(),
            cover_size,
            16.0,
            app.current_dominant,
            p,
        ))
        .when(show_cover_overlay, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(gpui::linear_gradient(
                        180.0,
                        gpui::linear_color_stop(rgba(0x00000099), 0.0),
                        gpui::linear_color_stop(rgba(0x00000022), 0.35),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(gpui::linear_gradient(
                        0.0,
                        gpui::linear_color_stop(rgba(0x000000aa), 0.0),
                        gpui::linear_color_stop(rgba(0x00000000), 0.42),
                    )),
            )
            // Top glassy 48x48 action bubbles: Like, Playlist, Queue, Lyrics
            .child(
                div()
                    .absolute()
                    .top(px(16.0))
                    .left(px(16.0))
                    .right(px(16.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("fs-cov-like")
                                    .w(px(48.0))
                                    .h(px(48.0))
                                    .rounded(px(999.0))
                                    .bg(rgba(0x00000066))
                                    .border_1()
                                    .border_color(rgba(0xffffff28))
                                    .hover(|s| s.bg(rgba(0x00000099)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            if let Some(ti) = track_idx_opt {
                                                this.toggle_like(ti, cx);
                                                this.like_burst_at = Some(Instant::now());
                                                cx.notify();
                                            }
                                        }),
                                    )
                                    .child(icons::icon(
                                        if is_liked { icons::HEART_FILLED } else { icons::HEART },
                                        20.0,
                                        if is_liked { rgb(0xff4f6d) } else { rgb(0xffffff) },
                                    )),
                            )
                            .child(
                                div()
                                    .id("fs-cov-pl")
                                    .w(px(48.0))
                                    .h(px(48.0))
                                    .rounded(px(999.0))
                                    .bg(if app.fs_playlist_picker_open { p.accent } else { rgba(0x00000066) })
                                    .border_1()
                                    .border_color(rgba(0xffffff28))
                                    .hover(|s| s.bg(rgba(0x00000099)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fs_playlist_picker_open = !this.fs_playlist_picker_open;
                                            cx.notify();
                                        }),
                                    )
                                    .child(icons::icon(
                                        icons::PLUS,
                                        20.0,
                                        if app.fs_playlist_picker_open { p.accent_fg } else { rgb(0xffffff) },
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("fs-cov-queue")
                                    .w(px(48.0))
                                    .h(px(48.0))
                                    .rounded(px(999.0))
                                    .bg(if split == FullscreenSplitPanel::Queue { p.accent } else { rgba(0x00000066) })
                                    .border_1()
                                    .border_color(rgba(0xffffff28))
                                    .hover(|s| s.bg(rgba(0x00000099)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fs_split_panel = if this.fs_split_panel == FullscreenSplitPanel::Queue {
                                                FullscreenSplitPanel::None
                                            } else {
                                                FullscreenSplitPanel::Queue
                                            };
                                            cx.notify();
                                        }),
                                    )
                                    .child(icons::icon(
                                        icons::LIST_MUSIC,
                                        20.0,
                                        if split == FullscreenSplitPanel::Queue { p.accent_fg } else { rgb(0xffffff) },
                                    )),
                            )
                            .child(
                                div()
                                    .id("fs-cov-lyrics")
                                    .w(px(48.0))
                                    .h(px(48.0))
                                    .rounded(px(999.0))
                                    .bg(if split == FullscreenSplitPanel::Lyrics { p.accent } else { rgba(0x00000066) })
                                    .border_1()
                                    .border_color(rgba(0xffffff28))
                                    .hover(|s| s.bg(rgba(0x00000099)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fs_split_panel = if this.fs_split_panel == FullscreenSplitPanel::Lyrics {
                                                FullscreenSplitPanel::None
                                            } else {
                                                FullscreenSplitPanel::Lyrics
                                            };
                                            cx.notify();
                                        }),
                                    )
                                    .child(icons::icon(
                                        icons::MIC,
                                        20.0,
                                        if split == FullscreenSplitPanel::Lyrics { p.accent_fg } else { rgb(0xffffff) },
                                    )),
                            ),
                    ),
            )
            // Left-edge Music Video trigger button
            .child(
                div()
                    .id("fs-cov-mv")
                    .absolute()
                    .left(px(16.0))
                    .top(px((cover_size - 48.0) * 0.5))
                    .w(px(48.0))
                    .h(px(48.0))
                    .rounded(px(999.0))
                    .bg(if has_local_mv { rgba(0x00000088) } else { rgba(0x00000066) })
                    .border_1()
                    .border_color(if has_local_mv { p.accent } else { rgba(0xffffff28) })
                    .hover(|s| s.bg(rgba(0x000000aa)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_music_video_for_current_track(cx);
                        }),
                    )
                    .child(icons::icon(
                        icons::CLAPPERBOARD,
                        20.0,
                        if has_local_mv { p.accent } else { rgb(0xffffff) },
                    )),
            )
            // Right-edge slim vertical glassy VolumePill
            .child(
                div()
                    .id("fs-cov-vol-pill")
                    .absolute()
                    .right(px(16.0))
                    .top(px((cover_size - 176.0) * 0.5))
                    .w(px(28.0))
                    .h(px(176.0))
                    .py(px(12.0))
                    .rounded(px(999.0))
                    .bg(rgba(0x00000066))
                    .border_1()
                    .border_color(rgba(0xffffff24))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_between()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                        let dy: f32 = ev.delta.pixel_delta(px(20.0)).y.into();
                        if dy.abs() > 0.1 {
                            this.adjust_volume_delta(if dy > 0.0 { 0.05 } else { -0.05 }, cx);
                        }
                    }))
                    .child(
                        div()
                            .w(px(4.0))
                            .h(px(120.0))
                            .rounded(px(999.0))
                            .bg(rgba(0xffffff33))
                            .flex()
                            .flex_col()
                            .justify_end()
                            .overflow_hidden()
                            .child(
                                div()
                                    .w_full()
                                    .h(gpui::relative(vol_ratio))
                                    .rounded(px(999.0))
                                    .bg(rgb(0xffffff)),
                            ),
                    )
                    .child(
                        div()
                            .id("fs-cov-mute")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.snapshot.muted = this.audio.toggle_mute();
                                cx.notify();
                            }))
                            .child(icons::icon(
                                if app.snapshot.muted { icons::VOLUME_MUTE } else { icons::VOLUME },
                                13.0,
                                rgb(0xffffff),
                            )),
                    ),
            )
            // Bottom bare shadowed transport icons
            .child(
                div()
                    .absolute()
                    .bottom(px(16.0))
                    .left(px(24.0))
                    .right(px(24.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(24.0))
                    .child(
                        div()
                            .id("fs-cov-shuf")
                            .p(px(8.0))
                            .rounded(px(999.0))
                            .hover(|s| s.bg(rgba(0xffffff20)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_shuffle(cx);
                                }),
                            )
                            .child(icons::icon(
                                icons::SHUFFLE,
                                20.0,
                                if shuffle_on { p.accent } else { rgba(0xffffffdd) },
                            )),
                    )
                    .child(
                        div()
                            .id("fs-cov-prev")
                            .p(px(8.0))
                            .rounded(px(999.0))
                            .hover(|s| s.bg(rgba(0xffffff20)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.play_previous(cx);
                                }),
                            )
                            .child(icons::icon(icons::SKIP_BACK, 24.0, rgb(0xffffff))),
                    )
                    .child(
                        div()
                            .id("fs-cov-play")
                            .w(px(56.0))
                            .h(px(56.0))
                            .rounded(px(999.0))
                            .bg(rgba(0xffffff26))
                            .border_1()
                            .border_color(rgba(0xffffff44))
                            .hover(|s| s.bg(rgba(0xffffff38)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_play_pause(cx);
                                }),
                            )
                            .child(icons::icon(
                                if is_playing { icons::PAUSE } else { icons::PLAY },
                                26.0,
                                rgb(0xffffff),
                            )),
                    )
                    .child(
                        div()
                            .id("fs-cov-next")
                            .p(px(8.0))
                            .rounded(px(999.0))
                            .hover(|s| s.bg(rgba(0xffffff20)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.play_next(true, cx);
                                }),
                            )
                            .child(icons::icon(icons::SKIP_FORWARD, 24.0, rgb(0xffffff))),
                    )
                    .child(
                        div()
                            .id("fs-cov-rep")
                            .p(px(8.0))
                            .rounded(px(999.0))
                            .hover(|s| s.bg(rgba(0xffffff20)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.queue.cycle_repeat();
                                    cx.notify();
                                }),
                            )
                            .child(icons::icon(
                                if repeat_mode == RepeatMode::One {
                                    icons::REPEAT_1
                                } else {
                                    icons::REPEAT
                                },
                                20.0,
                                if repeat_mode != RepeatMode::Off {
                                    p.accent
                                } else {
                                    rgba(0xffffffdd)
                                },
                            )),
                    ),
            )
            .when(app.fs_playlist_picker_open, |d2| d2.child(playlist_picker))
        });

    let details_and_seek = div()
        .w(px(cover_size))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgba(0xffffffaa))
                        .child(format_duration(pos)),
                )
                .child(
                    div()
                        .id("fs-seek-bar")
                        .relative()
                        .flex_1()
                        .h(px(16.0))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                this.dragging_seek = Some(true);
                                this.seek_from_click(true, ev.position.x, cx);
                            }),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded(px(999.0))
                                .bg(rgba(0xffffff2c))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(progress))
                                        .rounded(px(999.0))
                                        .bg(rgb(0xffffff)),
                                ),
                        )
                        .child(bounds_tracker(app.fs_seek_bounds.clone())),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgba(0xffffffaa))
                        .child(if is_live {
                            "LIVE".into()
                        } else {
                            format_duration(dur)
                        }),
                ),
        )
        .when(app.fs_show_details, |d| {
            d.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        div()
                            .id("fs-meta-title")
                            .font_family(crate::theme::FONT_DISPLAY)
                            .text_size(px(32.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffffff))
                            .truncate()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.85))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(ai) = cur_album_idx {
                                    this.navigate(NavPage::AlbumDetail(ai), cx);
                                }
                            }))
                            .child(title.clone()),
                    )
                    .child(
                        div()
                            .id("fs-meta-artist")
                            .text_size(px(18.0))
                            .text_color(rgba(0xffffffcc))
                            .truncate()
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(0xffffff)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(ai) = cur_artist_idx {
                                    this.navigate(NavPage::ArtistDetail(ai), cx);
                                }
                            }))
                            .child(artist.clone()),
                    )
                    .when(!album.is_empty(), |d2| {
                        d2.child(
                            div()
                                .text_size(px(13.0))
                                .text_color(rgba(0xffffff80))
                                .truncate()
                                .child(album.clone()),
                        )
                    }),
            )
        });

    let center_stage: AnyElement = match mode {
        FullscreenMode::Visualizer if milkdrop_active => {
            let mut style_bar = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .p(px(4.0))
                .rounded(px(999.0))
                .bg(rgba(0x00000066))
                .border_1()
                .border_color(rgba(0xffffff22));
            for s in crate::app::VisualizerStyle::ALL {
                let active = app.visualizer_style == s;
                style_bar = style_bar.child(
                    div()
                        .id(("md-viz-style", s as usize))
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded(px(999.0))
                        .bg(if active { rgba(0xffffff2a) } else { rgba(0x00000000) })
                        .hover(|st| st.bg(rgba(0xffffff1a)))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .font_weight(if active { FontWeight::BOLD } else { FontWeight::MEDIUM })
                        .text_color(if active { rgb(0xffffff) } else { rgba(0xffffffbb) })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.visualizer_style = s;
                            cx.notify();
                        }))
                        .child(s.label()),
                );
            }
            let preset_count = app.milkdrop_engine.preset_count();
            let engine_lbl = if app.milkdrop_engine.is_using_butterchurn() {
                "Butterchurn WebGL2"
            } else {
                "Warming Butterchurn…"
            };
            div()
                .flex_1()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .pb(px(16.0))
                .gap(px(8.0))
                .child(style_bar)
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgba(0xffffffaa))
                        .child(format!(
                            "{engine_lbl} · {preset_count} Electron MilkDrop presets · ← / → switch · Esc close"
                        )),
                )
                .into_any_element()
        }
        FullscreenMode::Visualizer => wave3_pages::render_visualizer_stage(
            app.visualizer_style,
            &app.snapshot.spectrum,
            app.current_dominant,
            art.as_deref(),
            title.clone(),
            artist.clone(),
            p,
            cx,
        ),
        _ => {
            let left_col = div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .when(!quality_lbl.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(999.0))
                            .bg(rgba(0x00000055))
                            .border_1()
                            .border_color(rgba(0xffffff1e))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(0xffffffcc))
                            .child(quality_lbl.clone()),
                    )
                })
                .child(cover_card)
                .child(details_and_seek);

            if split == FullscreenSplitPanel::None {
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(left_col)
                    .into_any_element()
            } else {
                let right_panel = if split == FullscreenSplitPanel::Queue {
                    render_fullscreen_split_queue(app, p, cx)
                } else {
                    crate::lyrics_view::render_apple_lyrics(app, p, true, window, cx)
                };
                div()
                    .flex_1()
                    .w_full()
                    .max_w(px(1240.0))
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(32.0))
                    .child(left_col)
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .max_w(px(680.0))
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(right_panel),
                    )
                    .into_any_element()
            }
        }
    };

    let album_hdr = if album.is_empty() { title.clone() } else { album.clone() };
    div()
        .id("lokal-fullscreen")
        .relative()
        .track_focus(&app.focus_handle)
        .on_key_down(cx.listener(|this, ev, w, cx| {
            this.touch_fullscreen_activity();
            this.handle_key_down(ev, w, cx);
        }))
        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
            let was_hidden = !this.fullscreen_chrome_visible();
            this.touch_fullscreen_activity();
            if was_hidden {
                cx.notify();
            }
            if let Some(is_fs) = this.dragging_seek {
                if ev.pressed_button == Some(MouseButton::Left) {
                    this.seek_from_click(is_fs, ev.position.x, cx);
                } else {
                    this.dragging_seek = None;
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _ev: &MouseUpEvent, _, _| {
                this.dragging_seek = None;
            }),
        )
        .size_full()
        .font_family(crate::theme::FONT_UI)
        .bg(fullscreen_backdrop(app.displayed_dominant))
        .when_some(milkdrop_frame, |root, frame| {
            root.child(
                img(frame)
                    .absolute()
                    .inset_0()
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Fill),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(gpui::linear_gradient(
                        180.0,
                        gpui::linear_color_stop(rgba(0x00000044), 0.0),
                        gpui::linear_color_stop(rgba(0x00000077), 1.0),
                    )),
            )
        })
        .when_some(backdrop_assets, |root, assets| {
            root.child(
                img(assets.mesh.clone())
                    .absolute()
                    .inset_0()
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Fill),
            )
            .child(div().absolute().inset_0().bg(rgba(0x0000007a)))
        })
        .px(px(32.0))
        .py(px(16.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .when(chrome_visible, |root| {
            root.child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("fs-exit-btn")
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded(px(999.0))
                                    .bg(rgba(0xffffff18))
                                    .border_1()
                                    .border_color(rgba(0xffffff24))
                                    .hover(|s| s.bg(rgba(0xffffff28)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fullscreen = FullscreenMode::None;
                                        cx.notify();
                                    }))
                                    .child(icons::icon(icons::CLOSE, 15.0, rgb(0xffffff))),
                            )
                            .child(
                                div()
                                    .id("fs-lyrics-pill")
                                    .h(px(34.0))
                                    .px(px(16.0))
                                    .rounded(px(999.0))
                                    .bg(rgba(0xffffff18))
                                    .border_1()
                                    .border_color(rgba(0xffffff24))
                                    .hover(|s| s.bg(rgba(0xffffff28)))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fullscreen = FullscreenMode::Lyrics;
                                        cx.notify();
                                    }))
                                    .child(icons::icon(icons::MIC, 13.5, rgb(0xffffff)))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xffffff))
                                            .child("Lyrics"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("fs-playing-from")
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(ai) = cur_album_idx {
                                    this.navigate(NavPage::AlbumDetail(ai), cx);
                                }
                            }))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(0xffffff99))
                                    .child(if milkdrop_active {
                                        "FULL-SCREEN VISUALIZER"
                                    } else {
                                        "PLAYING FROM"
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xffffff))
                                    .truncate()
                                    .child(if milkdrop_active {
                                        format!("{title} — {artist}")
                                    } else {
                                        album_hdr
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .when(milkdrop_active, |d| {
                                let preset_name = app.milkdrop_engine.current_preset_name();
                                d.child(
                                    div()
                                        .h(px(32.0))
                                        .px(px(4.0))
                                        .rounded(px(999.0))
                                        .bg(rgba(0x00000066))
                                        .border_1()
                                        .border_color(rgba(0xffffff24))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .id("md-prev-preset")
                                                .w(px(24.0))
                                                .h(px(24.0))
                                                .rounded(px(999.0))
                                                .hover(|s| s.bg(rgba(0xffffff22)))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.milkdrop_engine.prev_preset(1.0);
                                                    cx.notify();
                                                }))
                                                .child(icons::icon(icons::CHEVRON_LEFT, 14.0, rgb(0xffffff))),
                                        )
                                        .child(
                                            div()
                                                .max_w(px(240.0))
                                                .px(px(4.0))
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(0xffffff))
                                                .truncate()
                                                .child(preset_name),
                                        )
                                        .child(
                                            div()
                                                .id("md-next-preset")
                                                .w(px(24.0))
                                                .h(px(24.0))
                                                .rounded(px(999.0))
                                                .hover(|s| s.bg(rgba(0xffffff22)))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.milkdrop_engine.next_preset(1.0);
                                                    cx.notify();
                                                }))
                                                .child(icons::icon(icons::CHEVRON_RIGHT, 14.0, rgb(0xffffff))),
                                        )
                                        .child(
                                            div()
                                                .id("md-rand-preset")
                                                .w(px(24.0))
                                                .h(px(24.0))
                                                .rounded(px(999.0))
                                                .hover(|s| s.bg(rgba(0xffffff22)))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.milkdrop_engine.random_preset(1.5);
                                                    cx.notify();
                                                }))
                                                .child(icons::icon(icons::SHUFFLE, 12.0, rgba(0xffffffcc))),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .id("fs-viz-btn")
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded(px(999.0))
                                    .bg(if mode == FullscreenMode::Visualizer { p.accent } else { rgba(0xffffff18) })
                                    .border_1()
                                    .border_color(if mode == FullscreenMode::Visualizer { p.accent } else { rgba(0xffffff24) })
                                    .hover(|s| s.bg(rgba(0xffffff28)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fullscreen = if this.fullscreen == FullscreenMode::Visualizer {
                                            FullscreenMode::Player
                                        } else {
                                            FullscreenMode::Visualizer
                                        };
                                        cx.notify();
                                    }))
                                    .child(icons::icon(
                                        icons::WAVEFORM,
                                        14.5,
                                        if mode == FullscreenMode::Visualizer { p.accent_fg } else { rgb(0xffffff) },
                                    )),
                            )
                            .child(
                                div()
                                    .id("fs-auto-lyr-btn")
                                    .h(px(34.0))
                                    .px(px(12.0))
                                    .rounded(px(999.0))
                                    .bg(if app.fs_auto_lyrics { p.accent } else { rgba(0xffffff18) })
                                    .border_1()
                                    .border_color(if app.fs_auto_lyrics { p.accent } else { rgba(0xffffff24) })
                                    .hover(|s| s.bg(rgba(0xffffff28)))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if app.fs_auto_lyrics { p.accent_fg } else { rgb(0xffffff) })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fs_auto_lyrics = !this.fs_auto_lyrics;
                                        if this.fs_auto_lyrics && this.current_lyrics.is_some() {
                                            this.fs_split_panel = FullscreenSplitPanel::Lyrics;
                                        }
                                        cx.notify();
                                    }))
                                    .child("Auto Lyrics"),
                            )
                            .child(
                                div()
                                    .id("fs-eye-btn")
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded(px(999.0))
                                    .bg(if app.fs_show_details { rgba(0xffffff24) } else { rgba(0xffffff14) })
                                    .border_1()
                                    .border_color(rgba(0xffffff24))
                                    .hover(|s| s.bg(rgba(0xffffff2c)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fs_show_details = !this.fs_show_details;
                                        cx.notify();
                                    }))
                                    .child(icons::icon(
                                        if app.fs_show_details { icons::EYE } else { icons::EYE_OFF },
                                        14.5,
                                        rgb(0xffffff),
                                    )),
                            ),
                    ),
            )
        })
        .child(center_stage)
        .into_any_element()
}
