use crate::app::{FullscreenMode, InspectorTab, LokalApp, NavPage, TextInputTarget};
use crate::extra_pages;
use crate::pages;
use crate::icons;
use crate::theme::{ThemePalette, inspector_backdrop, rgb_with_alpha};
use crate::wave3_pages;
use crate::widgets::{
    accent_color_for_index, artwork_box, artwork_box_with_source, bounds_tracker, mix_collage,
    pill_button, quality_badge,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement, ScrollEvent,
    StatefulInteractiveElement, Styled, StyledImage, Window, WindowControlArea, div, img, px, rgb,
    rgba,
};
use lokal_core::lyrics::{LyricsProvider, active_line_index};
use lokal_core::model::{PlaybackStatus, RepeatMode, format_duration};

pub fn render_root(
    app: &mut LokalApp,
    window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let p = app.palette();

    if app.show_music_video {
        return render_music_video_overlay(app, window, cx);
    }

    if app.fullscreen != FullscreenMode::None {
        return render_fullscreen(app, window, cx);
    }

    let main_content = match &app.page {
        NavPage::Home => pages::render_home(app, window, cx),
        NavPage::Library => pages::render_track_list_page(
            app,
            "LIBRARY".into(),
            format!(
                "{} tracks · {} albums · {} artists",
                app.library.stats.total_tracks,
                app.library.stats.total_albums,
                app.library.stats.total_artists
            ),
            true,
            None,
            window,
            cx,
        ),
        NavPage::Search => crate::wave3_pages::render_search(app, window, cx),
        NavPage::Online => wave3_pages::render_online(app, window, cx),
        NavPage::ProviderPlaylist { provider, id } => {
            let prov = *provider;
            let pid = id.clone();
            crate::wave3_pages::render_provider_playlist(app, prov, &pid, window, cx)
        }
        NavPage::Recap => extra_pages::render_recap(app, window, cx),
        NavPage::Liked => {
            let total_dur: f64 = app
                .filtered_tracks
                .iter()
                .filter_map(|&i| app.library.tracks.get(i))
                .map(|t| t.duration_secs.max(0.0))
                .sum();
            let hero = pages::TrackListHero {
                artwork: None,
                badge: "COLLECTION".into(),
                title: "Liked Songs".into(),
                subtitle: format!(
                    "{} hearted tracks · {}",
                    app.library.stats.liked_count,
                    format_duration(total_dur)
                ),
                tint: lokal_core::model::RgbColor::DEFAULT_ACCENT,
                back_target: NavPage::Library,
                back_label: "← Library",
                playlist_id: None,
                playlist_mosaic: Vec::new(),
                is_liked: true,
            };
            pages::render_track_list_page(
                app,
                "LIKED SONGS".into(),
                String::new(),
                false,
                Some(hero),
                window,
                cx,
            )
        }
        NavPage::SmartPlaylist(kind) => {
            let k = *kind;
            pages::render_track_list_page(
                app,
                k.title().to_uppercase(),
                format!("{} · {} tracks", k.description(), app.filtered_tracks.len()),
                false,
                None,
                window,
                cx,
            )
        }
        NavPage::Playlist(pl_id) => {
            let pl_opt = app.playlists.iter().find(|pl| &pl.id == pl_id).cloned();
            let name = pl_opt
                .as_ref()
                .map(|pl| pl.name.clone())
                .unwrap_or_else(|| "Playlist".into());
            let cover = pl_opt.as_ref().and_then(|pl| pl.cover_path.clone());
            let desc = pl_opt
                .as_ref()
                .and_then(|pl| pl.description.clone())
                .filter(|s| !s.trim().is_empty());
            let is_smart = pl_opt.as_ref().and_then(|pl| pl.smart_rules.as_ref()).is_some();
            let sync_tag = pl_opt
                .as_ref()
                .and_then(|pl| pl.sync_platform.as_ref())
                .map(|s| format!(" · Synced ({s})"))
                .unwrap_or_default();
            let total_dur: f64 = app
                .filtered_tracks
                .iter()
                .filter_map(|&i| app.library.tracks.get(i))
                .map(|t| t.duration_secs.max(0.0))
                .sum();
            let mut mosaic = Vec::with_capacity(4);
            if let Some(ref pl) = pl_opt {
                for tid in &pl.track_ids {
                    if let Some(&tidx) = app.library.id_to_index.get(tid) {
                        if let Some(art) = app.library.tracks.get(tidx).and_then(|t| t.artwork_path.as_deref()) {
                            if !mosaic.iter().any(|a: &String| a == art) {
                                mosaic.push(art.to_string());
                                if mosaic.len() >= 4 {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            let tint = mosaic
                .first()
                .map(|path| app.artwork.dominant_color(path))
                .unwrap_or_else(|| accent_color_for_index(1));
            let sub = match desc {
                Some(d) => format!("{d} · {} tracks · {}{sync_tag}", app.filtered_tracks.len(), format_duration(total_dur)),
                None => format!("{} tracks · {}{sync_tag}", app.filtered_tracks.len(), format_duration(total_dur)),
            };
            let hero = pages::TrackListHero {
                artwork: cover,
                badge: if is_smart { "SMART PLAYLIST".into() } else { "PLAYLIST".into() },
                title: name.clone(),
                subtitle: sub,
                tint,
                back_target: NavPage::Library,
                back_label: "← Library",
                playlist_id: Some(pl_id.clone()),
                playlist_mosaic: mosaic,
                is_liked: false,
            };
            pages::render_track_list_page(
                app,
                name.to_uppercase(),
                String::new(),
                false,
                Some(hero),
                window,
                cx,
            )
        }
        NavPage::Albums => pages::render_albums(app, window, cx),
        NavPage::AlbumDetail(idx) => {
            let idx_val = *idx;
            let hero = app.library.albums.get(idx_val).map(|a| {
                let tint = a
                    .artwork_path
                    .as_deref()
                    .map(|path| app.artwork.dominant_color(path))
                    .unwrap_or_else(|| accent_color_for_index(idx_val));
                pages::TrackListHero {
                    artwork: a.artwork_path.clone(),
                    badge: format!(
                        "ALBUM{}",
                        a.year.map(|y| format!(" · {y}")).unwrap_or_default()
                    ),
                    title: a.name.clone(),
                    subtitle: format!(
                        "{} · {} tracks · {}",
                        a.artist,
                        a.track_indices.len(),
                        format_duration(a.total_duration_secs)
                    ),
                    tint,
                    back_target: NavPage::Albums,
                    back_label: "← Albums",
                    playlist_id: None,
                    playlist_mosaic: Vec::new(),
                    is_liked: false,
                }
            });
            pages::render_track_list_page(
                app,
                "Album".into(),
                String::new(),
                false,
                hero,
                window,
                cx,
            )
        }
        NavPage::Artists => pages::render_artists(app, window, cx),
        NavPage::ArtistDetail(idx) => {
            let idx_val = *idx;
            let hero = app.library.artists.get(idx_val).map(|a| {
                let tint = a
                    .artwork_path
                    .as_deref()
                    .map(|path| app.artwork.dominant_color(path))
                    .unwrap_or_else(|| accent_color_for_index(idx_val + 2));
                pages::TrackListHero {
                    artwork: a.artwork_path.clone(),
                    badge: "ARTIST".into(),
                    title: a.name.clone(),
                    subtitle: format!(
                        "{} albums · {} tracks · {} total plays",
                        a.album_count,
                        a.track_indices.len(),
                        a.total_plays
                    ),
                    tint,
                    back_target: NavPage::Artists,
                    back_label: "← Artists",
                    playlist_id: None,
                    playlist_mosaic: Vec::new(),
                    is_liked: false,
                }
            });
            pages::render_track_list_page(
                app,
                "Artist".into(),
                String::new(),
                false,
                hero,
                window,
                cx,
            )
        }
        NavPage::Genres => extra_pages::render_genres(app, window, cx),
        NavPage::GenreDetail(idx) => {
            let idx_val = *idx;
            let hero = app.library.genres.get(idx_val).map(|g| pages::TrackListHero {
                artwork: g.artwork_path.clone(),
                badge: "GENRE".into(),
                title: g.name.clone(),
                subtitle: format!(
                    "{} tracks · {}",
                    g.track_indices.len(),
                    format_duration(g.total_duration_secs)
                ),
                tint: accent_color_for_index(idx_val),
                back_target: NavPage::Genres,
                back_label: "← Genres",
                playlist_id: None,
                playlist_mosaic: Vec::new(),
                is_liked: false,
            });
            pages::render_track_list_page(
                app,
                "Genre".into(),
                String::new(),
                false,
                hero,
                window,
                cx,
            )
        }
        NavPage::NoGenreDetail => {
            let count = app.library.no_genre_track_indices.len();
            let dur: f64 = app
                .library
                .no_genre_track_indices
                .iter()
                .filter_map(|&i| app.library.tracks.get(i))
                .map(|t| t.duration_secs.max(0.0))
                .sum();
            let hero = Some(pages::TrackListHero {
                artwork: None,
                badge: "GENRE".into(),
                title: "No genre".into(),
                subtitle: format!("{count} untagged tracks · {}", format_duration(dur)),
                tint: lokal_core::model::RgbColor { r: 74, g: 82, b: 96 },
                back_target: NavPage::Genres,
                back_label: "← Genres",
                playlist_id: None,
                playlist_mosaic: Vec::new(),
                is_liked: false,
            });
            pages::render_track_list_page(
                app,
                "No genre".into(),
                String::new(),
                false,
                hero,
                window,
                cx,
            )
        }
        NavPage::Videos => extra_pages::render_videos(app, window, cx),
        NavPage::Radio => extra_pages::render_radio(app, window, cx),
        NavPage::CastRemote => wave3_pages::render_cast_remote(app, window, cx),
        NavPage::AudioQuality => pages::render_quality_audit(app, window, cx),
        NavPage::EngineEq => pages::render_engine_eq(app, window, cx),
        NavPage::Settings => extra_pages::render_settings(app, window, cx),
    };

    let mut shell = div()
        .id("lokal-root")
        .track_focus(&app.focus_handle)
        .on_key_down(cx.listener(LokalApp::handle_key_down))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.dismiss_overlays(cx);
            }),
        )
        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
            if let Some(is_fs) = this.dragging_seek {
                if ev.pressed_button == Some(MouseButton::Left) {
                    this.seek_from_click(is_fs, ev.position.x, cx);
                } else {
                    this.dragging_seek = None;
                }
            }
            if let Some(is_fs) = this.dragging_volume {
                if ev.pressed_button == Some(MouseButton::Left) {
                    this.volume_from_click(is_fs, ev.position.x, cx);
                } else {
                    this.dragging_volume = None;
                }
            }
            if let Some(band) = this.dragging_eq_band {
                if ev.pressed_button == Some(MouseButton::Left) {
                    this.eq_band_from_click(band, ev.position.y, cx);
                } else {
                    this.dragging_eq_band = None;
                }
            }
            if let Some(last_x) = this.cover_flow_drag_last_x {
                if ev.pressed_button == Some(MouseButton::Left) {
                    let cur_x = f32::from(ev.position.x);
                    let dx = cur_x - last_x;
                    let t_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs_f64() * 1000.0)
                        .unwrap_or(0.0);
                    this.cover_flow_drag_last_x = Some(cur_x);
                    this.cover_flow_drag_total += dx.abs();
                    this.cover_flow_drag_samples
                        .push(lokal_core::cover_flow::VelocitySample { t_ms, x: cur_x });
                    if this.cover_flow_drag_samples.len() > 6 {
                        this.cover_flow_drag_samples.remove(0);
                    }
                    let n = this.cover_flow_picks.len();
                    let sw = this
                        .cover_flow_bounds
                        .get()
                        .map(|b| f32::from(b.size.width))
                        .unwrap_or(1080.0);
                    let cs = (sw * 0.30).clamp(220.0, 320.0);
                    let px_per = lokal_core::cover_flow::flow_pixels_per_cover(
                        cs,
                        this.settings.performance_mode,
                    );
                    this.cover_flow_pos = lokal_core::cover_flow::flow_drag(
                        this.cover_flow_pos,
                        dx,
                        px_per,
                        n,
                    );
                    cx.notify();
                } else {
                    this.cover_flow_drag_last_x = None;
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _ev: &MouseUpEvent, _, cx| {
                this.dragging_seek = None;
                this.dragging_volume = None;
                this.dragging_eq_band = None;
                if this.cover_flow_drag_last_x.take().is_some() {
                    let n = this.cover_flow_picks.len();
                    if n > 0 {
                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs_f64() * 1000.0)
                            .unwrap_or(0.0);
                        let sw = this
                            .cover_flow_bounds
                            .get()
                            .map(|b| f32::from(b.size.width))
                            .unwrap_or(1080.0);
                        let cs = (sw * 0.30).clamp(220.0, 320.0);
                        let px_per = lokal_core::cover_flow::flow_pixels_per_cover(
                            cs,
                            this.settings.performance_mode,
                        );
                        let vel = lokal_core::cover_flow::flow_release_velocity(
                            &this.cover_flow_drag_samples,
                            now_ms,
                            px_per,
                        );
                        let plan = lokal_core::cover_flow::flow_coast_plan(
                            this.cover_flow_pos,
                            vel,
                            n,
                        );
                        this.cover_flow_drag_samples.clear();
                        this.cover_flow_target = Some(plan.target as f32);
                        this.cover_flow_last_tick = Some(std::time::Instant::now());
                        this.cover_flow_velocity = 0.0;
                        cx.notify();
                    }
                }
            }),
        )
        .size_full()
        .relative()
        .font_family(crate::theme::FONT_UI)
        .bg(p.bg)
        .text_color(p.text)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(render_top_bar(app, window, p, cx))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_row()
                .overflow_hidden()
                .child(render_sidebar(app, p, cx))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .opacity(0.45 + 0.55 * app.page_fade_anim.clamp(0.0, 1.0))
                        .pt(px((1.0 - app.page_fade_anim.clamp(0.0, 1.0)) * 8.0))
                        .child(bounds_tracker(app.main_content_bounds.clone()))
                        .child(main_content),
                )
                .when(app.inspector_anim > 0.01, |d| {
                    d.child(render_inspector(app, window, p, cx))
                }),
        );

    let floating_bar = app.settings.player_bar_surface != "off";
    if floating_bar {
        shell = shell.child(
            div()
                .absolute()
                .left(px(12.0))
                .right(px(12.0))
                .bottom(px(12.0))
                .child(render_player_bar(app, p, cx)),
        );
    } else {
        shell = shell.child(render_player_bar(app, p, cx));
    }

    // Floating Devices / Lokal Link v2 Popover
    if app.show_devices_popover {
        shell = shell.child(render_devices_popover(app, p, cx));
    }

    // Floating Downloads Popover
    if app.show_downloads_popover {
        shell = shell.child(crate::modals::render_downloads_popover(app, p, cx));
    }

    // Omnibox Search History Dropdown
    if app.show_search_history && !app.settings.search_history.is_empty() {
        let mut hist = div().flex().flex_col().gap(px(2.0));
        for (i, q) in app.settings.search_history.iter().take(8).enumerate() {
            let q_pick = q.clone();
            let q_show = q.clone();
            hist = hist.child(
                div()
                    .id(("search-hist-item", i))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .hover(move |s| s.bg(p.surface3))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(p.text)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.search_query = q_pick.clone();
                            this.show_search_history = false;
                            this.input_target = TextInputTarget::None;
                            this.recompute_filtered_tracks();
                            this.page = NavPage::Library;
                            cx.notify();
                        }),
                    )
                    .child(format!("↺  {q_show}")),
            );
        }
        shell = shell.child(
            div()
                .absolute()
                .top(px(40.0))
                .left(px(0.0))
                .right(px(0.0))
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("search-history-dropdown")
                        .w(px(440.0))
                        .p(px(8.0))
                        .rounded(px(12.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border2)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(hist),
                ),
        );
    }

    // Audio Pipeline Signal Path Modal
    if app.show_pipeline_modal {
        shell = shell.child(crate::modals::render_pipeline_modal(app, p, cx));
    }

    // AutoEQ 466-Profile Headphone Modal
    if app.show_autoeq_modal {
        shell = shell.child(crate::modals::render_autoeq_modal(app, p, cx));
    }

    // Followed Artists Modal (Home → Releases)
    if app.show_followed_artists_modal {
        shell = shell.child(crate::modals::render_followed_artists_modal(app, p, cx));
    }

    // Online Release / Album Details Modal
    if app.show_online_album_modal {
        shell = shell.child(crate::modals::render_online_album_modal(app, p, cx));
    }

    // Playlist Settings Modal (rename, description, custom cover, reset, delete)
    if app.show_playlist_settings_modal {
        shell = shell.child(crate::modals::render_playlist_settings_modal(app, p, cx));
    }

    // Floating Right-Click Track Context Menu
    if app.context_menu.is_some() {
        shell = shell.child(render_context_menu(app, p, cx));
    }

    if let Some(msg) = app.active_toast() {
        shell = shell.child(
            div()
                .absolute()
                .bottom(px(if floating_bar { 104.0 } else { 88.0 }))
                .left(px(0.0))
                .right(px(0.0))
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(999.0))
                        .bg(rgba(0x18181cf0))
                        .border_1()
                        .border_color(rgba(0xffffff22))
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .child(msg.to_string()),
                ),
        );
    }

    shell.into_any_element()
}

fn render_top_bar(
    app: &LokalApp,
    window: &Window,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let search_focused = app.input_target == TextInputTarget::GlobalSearch;
    let search_text = if app.search_query.is_empty() {
        if search_focused {
            "What do you want to play? Or paste a link|".to_string()
        } else {
            "What do you want to play? Or paste a link".to_string()
        }
    } else if search_focused {
        format!("{}|", app.search_query)
    } else {
        app.search_query.clone()
    };

    let remote_on = app.remote_server.is_some();
    let connected_n = app
        .remote_server
        .as_ref()
        .map(|s| s.connected_devices().len())
        .unwrap_or(0);
    let active_dl = app
        .downloads
        .iter()
        .filter(|j| matches!(j.status, lokal_core::online::DownloadStatus::Downloading))
        .count();
    let is_max = window.is_maximized();

    div()
        .h(px(36.0))
        .w_full()
        .pl(px(12.0))
        .pr(px(0.0))
        .bg(p.surface)
        .border_b_1()
        .border_color(p.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        // Left zone: Draggable brand + Settings + Downloads + Drag spacer
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .h_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .h_full()
                        .pr(px(8.0))
                        .flex()
                        .items_center()
                        .window_control_area(WindowControlArea::Drag)
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.muted)
                        .child("LOKAL MUSIC"),
                )
                .child(
                    div()
                        .id("top-settings-btn")
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded_full()
                        .bg(if app.page == NavPage::Settings {
                            p.accent_dim
                        } else {
                            rgba(0x00000000)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(NavPage::Settings, cx)))
                        .child(icons::icon(
                            icons::SETTINGS,
                            14.5,
                            if app.page == NavPage::Settings { p.accent } else { p.muted },
                        )),
                )
                .child(
                    div()
                        .id("top-downloads-btn")
                        .px(px(8.0))
                        .h(px(26.0))
                        .rounded_full()
                        .bg(if app.show_downloads_popover || active_dl > 0 {
                            p.accent_dim
                        } else {
                            rgba(0x00000000)
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.show_devices_popover = false;
                                this.show_downloads_popover = !this.show_downloads_popover;
                                cx.notify();
                            }),
                        )
                        .child(icons::icon(
                            icons::DOWNLOAD,
                            14.0,
                            if active_dl > 0 || app.show_downloads_popover { p.accent } else { p.muted },
                        ))
                        .when(active_dl > 0, |d| {
                            d.child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.accent)
                                    .child(format!("{active_dl}")),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                ),
        )
        // Center zone: Home circle + omnibox with inline Flow button + Cast + Link
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("top-home-btn")
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded_full()
                        .bg(if app.page == NavPage::Home { p.surface3 } else { p.surface2 })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3))
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(NavPage::Home, cx)))
                        .child(icons::icon(
                            icons::HOME,
                            14.5,
                            if app.page == NavPage::Home { p.text } else { p.muted },
                        )),
                )
                .child(
                    div()
                        .id("top-search-box")
                        .w(px(440.0))
                        .h(px(28.0))
                        .pl(px(12.0))
                        .pr(px(4.0))
                        .rounded_full()
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if search_focused { p.accent } else { rgba(0x00000000) })
                        .hover(move |s| {
                            if search_focused {
                                s.border_color(p.accent)
                            } else {
                                s.border_color(p.border2)
                            }
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                window.focus(&this.focus_handle, cx);
                                this.input_target = TextInputTarget::GlobalSearch;
                                this.show_search_history = true;
                                this.text_selected_all = false;
                                if !matches!(this.page, NavPage::Search) {
                                    this.navigate(NavPage::Search, cx);
                                }
                                cx.notify();
                            }),
                        )
                        .child(icons::icon(icons::SEARCH, 13.5, p.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.0))
                                .text_color(if app.search_query.is_empty() {
                                    p.muted
                                } else {
                                    p.text
                                })
                                .truncate()
                                .child(search_text),
                        )
                        .when(!app.search_query.is_empty(), |d| {
                            d.child(
                                div()
                                    .id("clear-search-btn")
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.surface3))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.search_query.clear();
                                            this.recompute_filtered_tracks();
                                            cx.notify();
                                        }),
                                    )
                                    .child(icons::icon(icons::CLOSE, 11.5, p.muted)),
                            )
                        })
                        .child(div().w(px(1.0)).h(px(15.0)).bg(p.border2))
                        .child(
                            div()
                                .id("top-flow-btn")
                                .w(px(24.0))
                                .h(px(24.0))
                                .rounded_full()
                                .bg(if app.flow_active { p.accent_dim } else { rgba(0x00000000) })
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface3))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.start_flow_session(cx);
                                    }),
                                )
                                .child(icons::icon(
                                    icons::SHUFFLE,
                                    13.5,
                                    if app.flow_active { p.accent } else { p.muted },
                                )),
                        ),
                )
                .child(
                    div()
                        .id("top-cast-btn")
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.navigate(NavPage::CastRemote, cx);
                        }))
                        .child(icons::icon(
                            icons::CAST,
                            14.0,
                            if app.page == NavPage::CastRemote { p.accent } else { p.muted },
                        )),
                )
                .child(
                    div()
                        .id("top-devices-popover-btn")
                        .px(px(4.0))
                        .h(px(26.0))
                        .rounded_full()
                        .bg(if app.show_devices_popover {
                            p.accent_dim
                        } else {
                            rgba(0x00000000)
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.context_menu = None;
                                this.show_downloads_popover = false;
                                this.show_devices_popover = !this.show_devices_popover;
                                cx.notify();
                            }),
                        )
                        .child(icons::icon(
                            icons::SMARTPHONE,
                            14.0,
                            if remote_on || app.show_devices_popover {
                                p.accent
                            } else {
                                p.muted
                            },
                        ))
                        .when(connected_n > 0, |d| {
                            d.child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.accent)
                                    .child(format!("{connected_n}")),
                            )
                        }),
                ),
        )
        // Right zone: Drag spacer + Discord + Integrated Windows Caption Controls
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .h_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
                .child(
                    div()
                        .id("top-discord-btn")
                        .mr(px(4.0))
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.copy_to_clipboard(
                                "https://discord.com/invite/8bUGWChwpG".into(),
                                "Copied Discord invite URL",
                                cx,
                            );
                        }))
                        .child(icons::icon(icons::DISCORD, 14.5, p.muted)),
                )
                .child(
                    div()
                        .id("win-min-btn")
                        .w(px(36.0))
                        .h_full()
                        .window_control_area(WindowControlArea::Min)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .child(icons::icon(icons::MINUS, 12.0, p.muted)),
                )
                .child(
                    div()
                        .id("win-max-btn")
                        .w(px(36.0))
                        .h_full()
                        .window_control_area(WindowControlArea::Max)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .child(icons::icon(
                            if is_max { icons::RESTORE } else { icons::SQUARE },
                            11.0,
                            p.muted,
                        )),
                )
                .child(
                    div()
                        .id("win-close-btn")
                        .w(px(40.0))
                        .h_full()
                        .window_control_area(WindowControlArea::Close)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xff575766)))
                        .child(icons::icon(icons::CLOSE, 12.5, p.muted)),
                ),
        )
        .into_any_element()
}

fn render_devices_popover(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let remote_on = app.remote_server.is_some();
    let remote_url = app
        .remote_server
        .as_ref()
        .map(|s| s.base_url())
        .unwrap_or_else(|| "Server stopped".into());
    let connected = app
        .remote_server
        .as_ref()
        .map(|s| s.connected_devices())
        .unwrap_or_default();
    let url_for_copy = remote_url.clone();

    let mut conn_list = div().flex().flex_col().gap(px(4.0));
    if connected.is_empty() {
        conn_list = conn_list.child(
            div()
                .text_size(px(12.0))
                .text_color(p.muted)
                .child("No phones or browsers connected yet."),
        );
    } else {
        for dev in connected.iter().take(6) {
            conn_list = conn_list.child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(p.surface2)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(p.text)
                            .child(format!("📱 {}", dev.name)),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(p.green)
                            .child("● Online"),
                    ),
            );
        }
    }

    div()
        .id("devices-popover-panel")
        .absolute()
        .top(px(54.0))
        .right(px(16.0))
        .w(px(336.0))
        .p(px(16.0))
        .rounded(px(16.0))
        .bg(p.surface)
        .border_1()
        .border_color(p.border2)
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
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
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child("Lokal Link v2 & Remote"),
                )
                .child(
                    div()
                        .id("pop-toggle-remote")
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded(px(999.0))
                        .bg(if remote_on { p.accent } else { p.surface2 })
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if remote_on { p.accent_fg } else { p.text })
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_remote_server(cx)))
                        .child(if remote_on { "● ON" } else { "Start" }),
                ),
        )
        .child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(12.0))
                .bg(p.surface2)
                .border_1()
                .border_color(if remote_on { p.accent } else { p.border })
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if remote_on { p.accent } else { p.muted })
                        .truncate()
                        .child(remote_url),
                )
                .when(remote_on, |d| {
                    d.child(
                        div()
                            .id("pop-copy-url")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
                            .bg(p.surface3)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_to_clipboard(
                                    url_for_copy.clone(),
                                    "Copied Lokal Link URL to clipboard",
                                    cx,
                                );
                            }))
                            .child("Copy"),
                    )
                }),
        )
        .when(app.settings.remote_require_pin, |d| {
            d.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(p.accent_dim)
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(p.text)
                            .child("Pairing PIN"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.accent)
                            .child(app.settings.remote_pin.clone()),
                    ),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted2)
                        .child(format!("CONNECTED DEVICES ({})", connected.len())),
                )
                .child(conn_list),
        )
        .child(
            div()
                .id("pop-open-cast-page")
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.border)
                .hover(move |s| s.bg(p.surface3))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_devices_popover = false;
                    this.navigate(NavPage::CastRemote, cx);
                }))
                .child("Open Cast, Remote & Handoff →"),
        )
        .into_any_element()
}

fn render_context_menu(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let Some(ref menu) = app.context_menu else {
        return div().into_any_element();
    };
    let track_idx = menu.track_idx;
    let row_pos = menu.row_pos;
    let confirm_del = menu.confirm_delete;
    let liked = app
        .library
        .tracks
        .get(track_idx)
        .map(|t| t.liked)
        .unwrap_or(false);
    let left_x = menu.x.clamp(12.0, 960.0);
    let top_y = menu.y.clamp(54.0, 440.0);

    let item = |id_name: &'static str, label: &'static str, danger: bool| {
        div()
            .id(id_name)
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if danger { p.red } else { p.text })
            .cursor_pointer()
            .hover(move |s| s.bg(p.surface3))
            .child(label)
    };

    div()
        .id("track-context-menu")
        .absolute()
        .left(px(left_x))
        .top(px(top_y))
        .w(px(214.0))
        .p(px(8.0))
        .rounded(px(12.0))
        .bg(p.surface)
        .border_1()
        .border_color(p.border2)
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(item("ctx-play", "▶  Play Now", false).on_click(cx.listener(
            move |this, _, _, cx| {
                this.context_menu = None;
                if let Some(rp) = row_pos {
                    let list = this.filtered_tracks.clone();
                    this.play_list(list, rp, cx);
                } else {
                    this.play_list(vec![track_idx], 0, cx);
                }
            },
        )))
        .child(item("ctx-next", "↳  Play Next", false).on_click(cx.listener(
            move |this, _, _, cx| {
                this.context_menu = None;
                this.queue_play_next(track_idx, cx);
            },
        )))
        .child(item("ctx-append", "+  Add to Queue", false).on_click(cx.listener(
            move |this, _, _, cx| {
                this.context_menu = None;
                this.queue_append(track_idx, cx);
            },
        )))
        .child(
            item(
                "ctx-like",
                if liked { "♥  Unlike Track" } else { "♡  Like Track" },
                false,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.context_menu = None;
                this.toggle_like(track_idx, cx);
            })),
        )
        .child(div().h(px(1.0)).my(px(4.0)).bg(p.border))
        .child(item("ctx-tags", "✎  Edit Tags", false).on_click(cx.listener(
            move |this, _, _, cx| {
                this.context_menu = None;
                this.begin_edit_tags_for(track_idx, cx);
            },
        )))
        .child(item("ctx-album", "◎  Go to Album", false).on_click(cx.listener(
            move |this, _, _, cx| {
                this.context_menu = None;
                this.navigate_to_track_album(track_idx, cx);
            },
        )))
        .child(item("ctx-artist", "◉  Go to Artist", false).on_click(cx.listener(
            move |this, _, _, cx| {
                this.context_menu = None;
                this.navigate_to_track_artist(track_idx, cx);
            },
        )))
        .child(item("ctx-reveal", "📁  Reveal File Folder", false).on_click(cx.listener(
            move |this, _, _, cx| {
                this.context_menu = None;
                this.reveal_track_folder(track_idx, cx);
            },
        )))
        .child(div().h(px(1.0)).my(px(4.0)).bg(p.border))
        .child(
            item(
                "ctx-delete",
                if confirm_del {
                    "⚠  Confirm Delete?"
                } else {
                    "🗑  Delete from Library"
                },
                true,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if confirm_del {
                    this.delete_track_from_library(track_idx, cx);
                } else if let Some(ref mut cm) = this.context_menu {
                    cm.confirm_delete = true;
                    cx.notify();
                }
            })),
        )
        .into_any_element()
}

fn render_sidebar(app: &LokalApp, p: ThemePalette, cx: &mut Context<LokalApp>) -> AnyElement {
    let collapsed = app.sidebar_anim_width < 110.0;
    let primary_nav: [(&'static [u8], &'static str, NavPage); 9] = [
        (icons::HOME, "Home", NavPage::Home),
        (icons::LIBRARY, "Library", NavPage::Library),
        (icons::BAR_CHART, "Recap", NavPage::Recap),
        (icons::DISC, "Albums", NavPage::Albums),
        (icons::TAGS, "Genres", NavPage::Genres),
        (icons::FILM, "Videos", NavPage::Videos),
        (icons::RADIO, "Stations", NavPage::Radio),
        (icons::USERS, "Artists", NavPage::Artists),
        (icons::WAVEFORM, "Quality", NavPage::AudioQuality),
    ];

    let mut nav_col = div().flex().flex_col().gap(px(2.0));
    // Brand row: CD mark + LOKAL + collapse icon
    nav_col = nav_col.child(
        div()
            .px(px(if collapsed { 0.0 } else { 8.0 }))
            .pb(px(12.0))
            .flex()
            .flex_row()
            .items_center()
            .when(collapsed, |d| d.justify_center())
            .when(!collapsed, |d| d.justify_between())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .when(!collapsed, |d| {
                        d.child(if crate::app::EMBEDDED_LOGO_IS_REAL {
                            gpui::img(app.logo_image.clone())
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded_full()
                                .into_any_element()
                        } else {
                            crate::widgets::cd_brand_mark(22.0, p.accent)
                        })
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("LOKAL"),
                        )
                    }),
            )
            .child(
                div()
                    .id("sidebar-collapse-btn")
                    .w(px(26.0))
                    .h(px(26.0))
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.surface2))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.sidebar_collapsed = !this.settings.sidebar_collapsed;
                        this.save_settings();
                        cx.notify();
                    }))
                    .child(icons::icon(
                        if app.settings.sidebar_collapsed {
                            icons::PANEL_LEFT_OPEN
                        } else {
                            icons::PANEL_LEFT_CLOSE
                        },
                        15.0,
                        p.muted,
                    )),
            ),
    );

    // User profile row (matches Electron e01_home.png: circular avatar + username)
    if let Some(ref user) = app.user_profile {
        let uname = user.username.clone();
        let avatar = user.avatar_path.clone();
        nav_col = nav_col.child(
            div()
                .px(px(if collapsed { 0.0 } else { 8.0 }))
                .py(px(4.0))
                .mb(px(4.0))
                .flex()
                .flex_row()
                .items_center()
                .when(collapsed, |d| d.justify_center())
                .gap(px(8.0))
                .child(artwork_box(
                    avatar.as_deref(),
                    26.0,
                    999.0,
                    accent_color_for_index(1),
                    p,
                ))
                .when(!collapsed, |d| {
                    d.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text)
                            .truncate()
                            .child(uname),
                    )
                }),
        );
    }

    for (idx, (svg_icon, label, page)) in primary_nav.into_iter().enumerate() {
        let active = app.page == page
            || (page == NavPage::Artists && matches!(app.page, NavPage::ArtistDetail(_)))
            || (page == NavPage::Albums && matches!(app.page, NavPage::AlbumDetail(_)))
            || (page == NavPage::Genres
                && matches!(app.page, NavPage::GenreDetail(_) | NavPage::NoGenreDetail));
        let page_target = page.clone();
        nav_col = nav_col.child(
            div()
                .id(("nav-item", idx))
                .px(px(if collapsed { 0.0 } else { 10.0 }))
                .py(px(if app.settings.compact_density { 5.5 } else { 7.5 }))
                .rounded(px(8.0))
                .bg(if active { p.accent_dim } else { rgba(0x00000000) })
                .hover(move |s| s.bg(if active { p.accent_dim } else { p.surface2 }))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(page_target.clone(), cx);
                }))
                .flex()
                .flex_row()
                .items_center()
                .when(collapsed, |d| d.justify_center())
                .gap(px(12.0))
                .child(icons::icon(svg_icon, 15.0, if active { p.accent } else { p.muted }))
                .when(!collapsed, |d| {
                    d.child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if active { p.accent } else { p.muted })
                            .child(label),
                    )
                }),
        );
    }

    let floating_bar = app.settings.player_bar_surface != "off";
    let mut pl_col = div()
        .id("sidebar-playlists-scroll")
        .track_scroll(&app.sidebar_playlists_scroll)
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            if this
                .sidebar_playlists_smooth
                .handle_wheel(ev, &this.sidebar_playlists_scroll, window)
            {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .pb(px(if floating_bar { 104.0 } else { 12.0 }))
        .flex()
        .flex_col()
        .gap(px(2.0));

    // Liked Songs
    let liked_active = app.page == NavPage::Liked;
    pl_col = pl_col.child(
        div()
            .id("nav-liked-songs")
            .px(px(8.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(if liked_active { p.accent_dim } else { rgba(0x00000000) })
            .hover(move |s| s.bg(if liked_active { p.accent_dim } else { p.surface2 }))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.navigate(NavPage::Liked, cx)))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(8.0))
                    .bg(p.accent_dim)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::HEART_FILLED, 13.0, p.accent)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if liked_active { p.accent } else { p.text })
                    .truncate()
                    .child("Liked Songs"),
            ),
    );

    if app.input_target == TextInputTarget::NewPlaylist {
        let preview = if app.new_playlist_name.is_empty() {
            "Playlist name… (Enter)|".to_string()
        } else {
            format!("{}|", app.new_playlist_name)
        };
        pl_col = pl_col.child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.accent)
                .text_size(px(12.0))
                .text_color(p.text)
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(preview),
        );
    }

    let pl_filter_q = app.playlist_filter_query.trim().to_ascii_lowercase();
    for (idx, pl) in app.playlists.iter().enumerate() {
        if !pl_filter_q.is_empty() && !pl.name.to_ascii_lowercase().contains(&pl_filter_q) {
            continue;
        }
        let active = app.page == NavPage::Playlist(pl.id.clone());
        let pl_id = pl.id.clone();
        let name = pl.name.clone();
        let tint = accent_color_for_index(idx + 1);
        let pl_thumb: AnyElement = if pl.cover_path.is_some() {
            artwork_box(pl.cover_path.as_deref(), 28.0, 5.0, tint, p)
        } else {
            let mut arts: Vec<String> = Vec::with_capacity(4);
            for tid in &pl.track_ids {
                if let Some(&tidx) = app.library.id_to_index.get(tid) {
                    if let Some(art) = app.library.tracks.get(tidx).and_then(|t| t.artwork_path.as_deref()) {
                        if !arts.iter().any(|a| a == art) {
                            arts.push(art.to_string());
                            if arts.len() >= 4 {
                                break;
                            }
                        }
                    }
                }
            }
            if arts.len() >= 2 {
                mix_collage(&arts, 28.0, tint, p)
            } else {
                artwork_box(arts.first().map(|s| s.as_str()), 28.0, 5.0, tint, p)
            }
        };
        pl_col = pl_col.child(
            div()
                .id(("nav-pl", idx))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(if active { p.accent_dim } else { rgba(0x00000000) })
                .hover(move |s| s.bg(if active { p.accent_dim } else { p.surface2 }))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(NavPage::Playlist(pl_id.clone()), cx);
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(pl_thumb)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.0))
                        .text_color(if active { p.accent } else { p.muted })
                        .truncate()
                        .child(name),
                ),
        );
    }

    // Spotify & YouTube Music linked playlist sections (1:1 Electron Sidebar.jsx)
    for (section_title, list, prov) in [
        (
            "SPOTIFY",
            &app.spotify_playlists,
            lokal_core::provider_playlists::ProviderKind::Spotify,
        ),
        (
            "YOUTUBE MUSIC",
            &app.youtube_playlists,
            lokal_core::provider_playlists::ProviderKind::YouTube,
        ),
    ] {
        if list.is_empty() {
            continue;
        }
        let filtered_prov: Vec<&lokal_core::provider_playlists::ProviderPlaylist> = list
            .iter()
            .filter(|pl| pl_filter_q.is_empty() || pl.name.to_ascii_lowercase().contains(&pl_filter_q))
            .filter(|pl| {
                app.show_hidden_provider_playlists
                    || !app
                        .hidden_provider_playlists
                        .contains(&format!("{}:{}", prov.key_prefix(), pl.id))
            })
            .collect();
        if filtered_prov.is_empty() && !pl_filter_q.is_empty() {
            continue;
        }
        pl_col = pl_col.child(
            div()
                .px(px(8.0))
                .pt(px(16.0))
                .pb(px(4.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted2)
                        .child(section_title),
                )
                .child(
                    div()
                        .id((
                            "toggle-hidden-prov",
                            if prov == lokal_core::provider_playlists::ProviderKind::Spotify {
                                1usize
                            } else {
                                2usize
                            },
                        ))
                        .text_size(px(11.0))
                        .text_color(p.muted2)
                        .cursor_pointer()
                        .hover(|s| s.text_color(p.text))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_hidden_provider_playlists = !this.show_hidden_provider_playlists;
                            cx.notify();
                        }))
                        .child(if app.show_hidden_provider_playlists { "Hide" } else { "All" }),
                ),
        );
        for (pidx, ppl) in filtered_prov.into_iter().take(40).enumerate() {
            let pid = ppl.id.clone();
            let pname = ppl.name.clone();
            let active = matches!(
                &app.page,
                NavPage::ProviderPlaylist { provider, id } if *provider == prov && id == &pid
            );
            let tint = accent_color_for_index(pidx + 3);
            let key_base = format!("{}:{}", prov.key_prefix(), pid);
            pl_col = pl_col.child(
                div()
                    .id(("nav-prov-pl", pidx + if prov == lokal_core::provider_playlists::ProviderKind::Spotify { 10_000 } else { 20_000 }))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(8.0))
                    .bg(if active { p.accent_dim } else { rgba(0x00000000) })
                    .hover(move |s| s.bg(if active { p.accent_dim } else { p.surface2 }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_provider_playlist(prov, pid.clone(), cx);
                    }))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(artwork_box(ppl.thumbnail.as_deref(), 28.0, 4.0, tint, p))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.0))
                            .text_color(if active { p.accent } else { p.muted })
                            .truncate()
                            .child(pname),
                    ),
            );
            let _ = key_base;
        }
    }

    div()
        .w(px(app.sidebar_anim_width.round()))
        .flex_shrink_0()
        .h_full()
        .overflow_hidden()
        .bg(p.surface)
        .border_r_1()
        .border_color(p.border)
        .px(px(if collapsed { 8.0 } else { 10.0 }))
        .pt(px(12.0))
        .pb(px(12.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(nav_col)
        .when(!collapsed, |d| {
            d.child(div().h(px(1.0)).w_full().bg(p.border))
                .child(
                    div()
                        .px(px(8.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.muted)
                                .child("PLAYLISTS"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .id("sidebar-pl-search-toggle")
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(8.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(p.surface2))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.playlist_filter_open = !this.playlist_filter_open;
                                                if this.playlist_filter_open {
                                                    this.input_target = TextInputTarget::PlaylistFilter;
                                                } else {
                                                    this.playlist_filter_query.clear();
                                                    if this.input_target == TextInputTarget::PlaylistFilter {
                                                        this.input_target = TextInputTarget::None;
                                                    }
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .child(icons::icon(
                                            icons::SEARCH,
                                            13.0,
                                            if app.playlist_filter_open { p.accent } else { p.muted },
                                        )),
                                )
                                .child(
                                    div()
                                        .id("import-m3u-sidebar")
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(8.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(p.surface2))
                                        .on_click(cx.listener(|this, _, _, cx| this.import_m3u_playlist(cx)))
                                        .child(icons::icon(icons::IMPORT, 13.0, p.muted)),
                                )
                                .child(
                                    div()
                                        .id("new-playlist-btn")
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(8.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(p.surface2))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.input_target = TextInputTarget::NewPlaylist;
                                                this.new_playlist_name.clear();
                                                cx.notify();
                                            }),
                                        )
                                        .child(icons::icon(icons::PLUS, 14.0, p.muted)),
                                ),
                        ),
                )
                .when(app.playlist_filter_open || !app.playlist_filter_query.is_empty(), |d| {
                    let pf_focused = app.input_target == TextInputTarget::PlaylistFilter;
                    let pf_txt = if app.playlist_filter_query.is_empty() {
                        if pf_focused { "Filter playlists…|".into() } else { "Filter playlists…".into() }
                    } else if pf_focused {
                        format!("{}|", app.playlist_filter_query)
                    } else {
                        app.playlist_filter_query.clone()
                    };
                    d.child(
                        div()
                            .id("sidebar-pl-filter")
                            .mx(px(4.0))
                            .h(px(26.0))
                            .px(px(8.0))
                            .rounded(px(8.0))
                            .bg(p.surface2)
                            .border_1()
                            .border_color(if pf_focused { p.accent } else { p.border })
                            .flex()
                            .items_center()
                            .text_size(px(11.0))
                            .text_color(if app.playlist_filter_query.is_empty() { p.muted2 } else { p.text })
                            .cursor_text()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.input_target = TextInputTarget::PlaylistFilter;
                                    this.text_selected_all = false;
                                    cx.notify();
                                }),
                            )
                            .child(pf_txt),
                    )
                })
                .child(pl_col)
        })
        .into_any_element()
}

fn render_inspector(
    app: &mut LokalApp,
    window: &mut Window,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    crate::backdrop::drain_dropped_images(window);
    crate::artwork_cache::drain_dropped_images(window);

    let tabs: [(&'static str, InspectorTab); 3] = [
        ("DETAILS", InspectorTab::Details),
        ("LYRICS", InspectorTab::Lyrics),
        ("QUEUE", InspectorTab::Queue),
    ];

    let mut tab_bar = div()
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(p.surface2)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0));
    for (idx, (label, tab)) in tabs.into_iter().enumerate() {
        let active = app.inspector_tab == tab;
        tab_bar = tab_bar.child(
            div()
                .id(("insp-tab", idx))
                .px(px(12.0))
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(if active { p.accent } else { rgba(0x00000000) })
                .text_size(px(11.0))
                .font_weight(FontWeight::BOLD)
                .text_color(if active { p.accent_fg } else { p.muted })
                .hover(move |s| {
                    if active {
                        s
                    } else {
                        s.text_color(p.text)
                    }
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.inspector_tab = tab;
                    cx.notify();
                }))
                .child(label),
        );
    }

    let body: AnyElement = match app.inspector_tab {
        InspectorTab::Details => render_inspector_details(app, window, p, cx),
        InspectorTab::Lyrics => div()
            .flex_1()
            .min_h_0()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .child(crate::lyrics_view::render_apple_lyrics(app, p, false, window, cx))
            .into_any_element(),
        InspectorTab::Queue => div()
            .flex_1()
            .min_h_0()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .child(render_inspector_queue(app, p, cx))
            .into_any_element(),
    };

    div()
        .w(px((308.0 * app.inspector_anim).round()))
        .flex_shrink_0()
        .h_full()
        .overflow_hidden()
        .opacity(app.inspector_anim.clamp(0.0, 1.0))
        .border_l_1()
        .border_color(p.border)
        .bg(p.surface)
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(16.0))
                .py(px(12.0))
                .flex_shrink_0()
                .border_b_1()
                .border_color(p.border)
                .bg(p.surface)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(tab_bar)
                .child(
                    div()
                        .id("close-inspector-btn")
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.inspector_open = false;
                            this.save_settings();
                            cx.notify();
                        }))
                        .child(icons::icon(icons::CHEVRON_RIGHT, 14.0, p.muted)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(body),
        )
        .into_any_element()
}

fn inspector_meta_row(
    label: &'static str,
    value: String,
    is_last: bool,
    fx: bool,
    on_album_click: Option<usize>,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let val_el: AnyElement = if let Some(tidx) = on_album_click {
        div()
            .id(("insp-meta-alb", tidx))
            .flex_1()
            .min_w_0()
            .text_size(px(12.0))
            .text_color(if fx { rgba(0xffffffd8) } else { p.text })
            .hover(move |s| {
                s.text_color(if fx { rgb(0xffffff) } else { p.accent })
            })
            .cursor_pointer()
            .truncate()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.navigate_to_track_album(tidx, cx);
            }))
            .child(value)
            .into_any_element()
    } else {
        div()
            .flex_1()
            .min_w_0()
            .text_size(px(12.0))
            .text_color(if fx { rgba(0xffffffcc) } else { p.muted })
            .truncate()
            .child(value)
            .into_any_element()
    };

    div()
        .py(px(8.0))
        .when(!is_last, |d| {
            d.border_b_1().border_color(if fx {
                rgba(0xffffff18)
            } else {
                p.border
            })
        })
        .flex()
        .flex_row()
        .items_start()
        .gap(px(12.0))
        .child(
            div()
                .w(px(74.0))
                .flex_shrink_0()
                .pt(px(2.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if fx { rgba(0xffffff75) } else { p.muted })
                .child(label),
        )
        .child(val_el)
        .into_any_element()
}

fn render_inspector_details(
    app: &mut LokalApp,
    window: &mut Window,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    if let Some(ref st) = app.active_station {
        if !app.editing_tags {
            let live = app.radio_now_playing.get(&st.id);
            let live_title = live
                .map(|n| n.title.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or(st.name.as_str());
            let live_artist = live
                .map(|n| n.artist.trim())
                .filter(|s| !s.is_empty());
            let art_url = live
                .and_then(|n| n.cover_url.as_deref())
                .or(st.favicon.as_deref());
            return div()
                .flex_1()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(artwork_box(art_url, 274.0, 12.0, app.current_dominant, p))
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(999.0))
                        .bg(p.accent)
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent_fg)
                        .child(format!("● LIVE · {}", st.name)),
                )
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child(live_title.to_string()),
                )
                .when_some(live_artist, |d, a| {
                    d.child(
                        div()
                            .text_size(px(13.0))
                            .text_color(p.muted)
                            .child(a.to_string()),
                    )
                })
                .child(
                    div()
                        .px(px(16.0))
                        .py(px(4.0))
                        .rounded(px(12.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .flex_col()
                        .child(inspector_meta_row("COUNTRY", st.country.clone(), false, false, None, p, cx))
                        .child(inspector_meta_row(
                            "CODEC",
                            format!("{} · {} kbps", st.codec, st.bitrate),
                            false,
                            false,
                            None,
                            p,
                            cx,
                        ))
                        .child(inspector_meta_row("TAGS", st.tags.clone(), true, false, None, p, cx)),
                )
                .into_any_element();
        }
    }

    let display_idx = if app.editing_tags {
        app.editing_tags_track_idx.or(app.current_track_index)
    } else {
        app.current_track_index
    };
    let Some(track_idx) = display_idx else {
        return div()
            .flex_1()
            .bg(p.surface)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(div().text_size(px(13.0)).text_color(p.muted).child("Nothing playing yet"))
            .child(div().text_size(px(12.0)).text_color(p.muted2).child("Select any track to start listening."))
            .into_any_element();
    };
    let Some(track) = app.library.tracks.get(track_idx) else {
        return div().into_any_element();
    };

    let fx = app.settings.dynamic_backdrop && !app.settings.performance_mode;
    let track_id = track.id.clone();
    let art = track.artwork_path.clone();
    let file_path = track.file_path.clone();
    let title = track.title.clone();
    let artist = track.artist.clone();
    let album = track.album.clone();
    let year = track.year.map(|y| y.to_string()).unwrap_or_default();
    let genre = track
        .genre
        .clone()
        .filter(|g| !g.trim().is_empty() && !g.trim().eq_ignore_ascii_case("music"))
        .unwrap_or_default();
    let track_num = track.track_num.map(|n| n.to_string()).unwrap_or_default();
    let bitrate = track
        .bitrate_kbps
        .filter(|&b| b > 0)
        .map(|b| format!("{b} kbps"))
        .unwrap_or_else(|| track.format_summary());
    let plays = track.play_count;

    let backdrop_assets = if fx {
        crate::backdrop::get_or_request(&track_id, art.as_deref(), Some(file_path.as_str()), app.current_dominant)
    } else {
        None
    };

    // Build clean metadata rows matching Electron home.webp
    let mut meta_items: Vec<(&'static str, String, Option<usize>)> = Vec::new();
    if !album.is_empty() {
        meta_items.push(("ALBUM", album.clone(), Some(track_idx)));
    }
    if !year.is_empty() {
        meta_items.push(("YEAR", year, None));
    }
    if !genre.is_empty() {
        meta_items.push(("GENRE", genre, None));
    }
    if !track_num.is_empty() {
        meta_items.push(("TRACK #", track_num, None));
    }
    if !bitrate.is_empty() {
        meta_items.push(("BITRATE", bitrate, None));
    }
    if plays > 0 {
        meta_items.push(("PLAYS", plays.to_string(), None));
    }

    let mut meta_card = div()
        .w_full()
        .rounded(px(12.0))
        .bg(if fx { rgba(0x0000005c) } else { p.surface2 })
        .border_1()
        .border_color(if fx { rgba(0xffffff1a) } else { p.border })
        .px(px(16.0))
        .py(px(4.0))
        .flex()
        .flex_col();
    let meta_len = meta_items.len();
    for (i, (lbl, val, click_alb)) in meta_items.into_iter().enumerate() {
        meta_card = meta_card.child(inspector_meta_row(
            lbl,
            val,
            i + 1 == meta_len,
            fx,
            click_alb,
            p,
            cx,
        ));
    }

    // Unified translucent segmented icon toolbar (matches Electron RightSidebar.jsx)
    let div_col = if fx { rgba(0xffffff1c) } else { p.border };
    let ico_col = if fx { rgba(0xffffffcc) } else { p.muted };
    let hover_bg = if fx { rgba(0xffffff18) } else { p.surface3 };
    let action_bar = div()
        .w_full()
        .rounded(px(12.0))
        .bg(if fx { rgba(0xffffff1f) } else { p.surface2 })
        .border_1()
        .border_color(if fx { rgba(0xffffff1c) } else { p.border })
        .overflow_hidden()
        .flex()
        .flex_row()
        .items_center()
        .child(
            div()
                .id("insp-fs-action")
                .flex_1()
                .py(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fullscreen = FullscreenMode::Player;
                    cx.notify();
                }))
                .child(icons::icon(icons::DISC, 15.0, ico_col)),
        )
        .child(div().w(px(1.0)).h(px(34.0)).bg(div_col))
        .child(
            div()
                .id("insp-lyr-fs-action")
                .flex_1()
                .py(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fullscreen = FullscreenMode::Lyrics;
                    cx.notify();
                }))
                .child(icons::icon(icons::MIC, 15.0, ico_col)),
        )
        .child(div().w(px(1.0)).h(px(34.0)).bg(div_col))
        .child({
            let has_local_mv = app
                .library
                .tracks
                .get(track_idx)
                .and_then(|t| app.match_downloaded_video_for_track(t))
                .is_some();
            div()
                .id("insp-mv-action")
                .flex_1()
                .py(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_music_video_for_current_track(cx);
                }))
                .child(icons::icon(
                    icons::CLAPPERBOARD,
                    15.0,
                    if has_local_mv { p.accent } else { ico_col },
                ))
        })
        .child(div().w(px(1.0)).h(px(34.0)).bg(div_col))
        .child(
            div()
                .id("insp-edittag-action")
                .flex_1()
                .py(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if this.editing_tags {
                            this.editing_tags = false;
                            this.editing_tags_track_idx = None;
                            this.input_target = TextInputTarget::None;
                            cx.notify();
                        } else {
                            this.begin_edit_tags_for(track_idx, cx);
                        }
                    }),
                )
                .child(icons::icon(
                    icons::EDIT,
                    14.5,
                    if app.editing_tags { p.accent } else { ico_col },
                )),
        );

    let title_block = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .id("insp-title-link")
                .text_size(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if fx { rgb(0xffffff) } else { p.text })
                .cursor_pointer()
                .hover(|s| s.opacity(0.88))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate_to_track_album(track_idx, cx);
                }))
                .child(title),
        )
        .child({
            let artist_click = artist.clone();
            div()
                .id("insp-artist-link")
                .text_size(px(13.0))
                .text_color(if fx { rgba(0xffffffb8) } else { p.muted })
                .cursor_pointer()
                .hover(move |s| {
                    s.text_color(if fx { rgb(0xffffff) } else { p.text })
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate_to_artist_name(&artist_click, cx);
                }))
                .child(artist)
        });

    let context_block = if !album.is_empty() {
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if fx { rgba(0xffffff80) } else { p.muted })
                        .child("PLAYING FROM ALBUM"),
                )
                .child(
                    div()
                        .id("insp-ctx-alb")
                        .text_size(px(12.0))
                        .text_color(if fx { rgba(0xffffffdc) } else { p.accent })
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.85))
                        .truncate()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.navigate_to_track_album(track_idx, cx);
                        }))
                        .child(album.clone()),
                ),
        )
    } else {
        None
    };

    let mut body_stack = div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(title_block)
        .when_some(context_block, |d, cb| d.child(cb))
        .child(action_bar);

    // Inline Add-to-Playlist picker
    if app.show_add_to_playlist {
        let mut pl_pick = div()
            .p(px(12.0))
            .rounded(px(12.0))
            .bg(if fx { rgba(0x00000066) } else { p.surface2 })
            .border_1()
            .border_color(p.accent)
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.accent)
                    .child("ADD TO PLAYLIST"),
            );
        if app.playlists.is_empty() {
            pl_pick = pl_pick.child(
                div()
                    .text_size(px(12.0))
                    .text_color(p.muted)
                    .child("Create a playlist with + in the sidebar first."),
            );
        } else {
            for (idx, pl) in app.playlists.iter().enumerate() {
                let pid = pl.id.clone();
                let pname = pl.name.clone();
                pl_pick = pl_pick.child(
                    div()
                        .id(("pick-pl", idx))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff12))
                        .hover(|s| s.bg(rgba(0xffffff24)))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.add_current_track_to_playlist(&pid, cx);
                        }))
                        .child(format!("+ {pname}")),
                );
            }
        }
        body_stack = body_stack.child(pl_pick);
    }

    // Inline On-Disk Metadata Tag Editor (toggled from toolbar edit icon or context menu)
    if app.editing_tags {
        body_stack = body_stack.child(
            div()
                .p(px(12.0))
                .rounded(px(12.0))
                .bg(if fx { rgba(0x00000066) } else { p.surface2 })
                .border_1()
                .border_color(p.accent)
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child("EDIT AUDIO TAGS (TAB · CTRL+A · ENTER)"),
                )
                .child(tag_input_row(
                    "Title",
                    &app.tag_title,
                    app.input_target == TextInputTarget::TagTitle,
                    TextInputTarget::TagTitle,
                    p,
                    cx,
                ))
                .child(tag_input_row(
                    "Artist",
                    &app.tag_artist,
                    app.input_target == TextInputTarget::TagArtist,
                    TextInputTarget::TagArtist,
                    p,
                    cx,
                ))
                .child(tag_input_row(
                    "Album",
                    &app.tag_album,
                    app.input_target == TextInputTarget::TagAlbum,
                    TextInputTarget::TagAlbum,
                    p,
                    cx,
                ))
                .child(tag_input_row(
                    "Genre",
                    &app.tag_genre,
                    app.input_target == TextInputTarget::TagGenre,
                    TextInputTarget::TagGenre,
                    p,
                    cx,
                ))
                .child(tag_input_row(
                    "Year",
                    &app.tag_year,
                    app.input_target == TextInputTarget::TagYear,
                    TextInputTarget::TagYear,
                    p,
                    cx,
                ))
                .child(
                    div()
                        .pt(px(4.0))
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("save-tags-btn")
                                .flex_1()
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.save_edited_tags(cx)))
                                .child("Save to File"),
                        )
                        .child(
                            div()
                                .id("cancel-tags-btn")
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(rgba(0xffffff18))
                                .text_size(px(12.0))
                                .text_color(p.text)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.editing_tags = false;
                                    this.editing_tags_track_idx = None;
                                    this.input_target = TextInputTarget::None;
                                    cx.notify();
                                }))
                                .child("Cancel"),
                        ),
                ),
        );
    }

    let side_card_view = app.side_card_view;
    let card_switcher = {
        let items: [(&'static str, crate::app::SideCardView); 3] = [
            ("Info", crate::app::SideCardView::Info),
            ("Lyrics", crate::app::SideCardView::Lyrics),
            ("MilkDrop", crate::app::SideCardView::Visualization),
        ];
        let mut row = div()
            .w_full()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(if fx { rgba(0x00000044) } else { p.surface2 })
            .border_1()
            .border_color(if fx { rgba(0xffffff1a) } else { p.border })
            .flex()
            .flex_row()
            .gap(px(2.0));
        for (idx, (lbl, target)) in items.into_iter().enumerate() {
            let active = side_card_view == target;
            row = row.child(
                div()
                    .id(("insp-card-tab", idx))
                    .flex_1()
                    .py(px(4.0))
                    .rounded(px(8.0))
                    .bg(if active {
                        if fx { rgba(0xffffff24) } else { p.accent_dim }
                    } else {
                        rgba(0x00000000)
                    })
                    .hover(|s| s.bg(rgba(0xffffff14)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .font_weight(if active { FontWeight::BOLD } else { FontWeight::MEDIUM })
                    .text_color(if active {
                        if fx { rgb(0xffffff) } else { p.accent }
                    } else if fx {
                        rgba(0xffffff99)
                    } else {
                        p.muted
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.side_card_auto_select_track_id = None;
                        this.side_card_view = target;
                        cx.notify();
                    }))
                    .child(lbl),
            );
        }
        row
    };

    let active_side_card: Option<AnyElement> = match side_card_view {
        crate::app::SideCardView::Info => {
            if meta_items_nonempty(meta_len) {
                Some(meta_card.into_any_element())
            } else {
                None
            }
        }
        crate::app::SideCardView::Lyrics => {
            Some(crate::lyrics_view::render_compact_lyrics_card(app, p, fx, window, cx))
        }
        crate::app::SideCardView::Visualization => {
            let md_frame = if app.fullscreen != FullscreenMode::Visualizer {
                app.milkdrop_engine.drain_dropped_images(window);
                if app.current_track_index != app.milkdrop_last_track_idx {
                    if app.milkdrop_last_track_idx.is_some() {
                        app.milkdrop_engine.random_preset(2.5);
                    }
                    app.milkdrop_last_track_idx = app.current_track_index;
                }
                let is_playing = app.snapshot.status == PlaybackStatus::Playing;
                app.milkdrop_engine.step_and_render(
                    &app.snapshot.spectrum,
                    &app.snapshot.waveform,
                    is_playing,
                )
            } else {
                None
            };
            let preset_name = app.milkdrop_engine.current_preset_name();
            let viz_card = div()
                .id("insp-card-viz-box")
                .relative()
                .w_full()
                .h(px(208.0))
                .rounded(px(12.0))
                .overflow_hidden()
                .bg(rgb(0x08080c))
                .border_1()
                .border_color(if fx { rgba(0xffffff1a) } else { p.border })
                .when_some(md_frame, |d, frame| {
                    d.child(
                        img(frame)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                })
                .child(
                    div()
                        .id("insp-viz-expand")
                        .absolute()
                        .top(px(8.0))
                        .right(px(8.0))
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(999.0))
                        .bg(rgba(0x0000008c))
                        .border_1()
                        .border_color(rgba(0xffffff24))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0x000000c8)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.visualizer_style = crate::app::VisualizerStyle::MilkDrop;
                            this.fullscreen = FullscreenMode::Visualizer;
                            cx.notify();
                        }))
                        .child(icons::icon(icons::MAXIMIZE, 13.0, rgb(0xffffff))),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(8.0))
                        .right(px(8.0))
                        .bottom(px(8.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(999.0))
                        .bg(rgba(0x00000099))
                        .border_1()
                        .border_color(rgba(0xffffff20))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id("insp-viz-prev")
                                .w(px(20.0))
                                .h(px(20.0))
                                .rounded(px(999.0))
                                .hover(|s| s.bg(rgba(0xffffff20)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.milkdrop_engine.prev_preset(1.0);
                                    cx.notify();
                                }))
                                .child(icons::icon(icons::CHEVRON_LEFT, 12.0, rgb(0xffffff))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(0xffffff))
                                .truncate()
                                .child(preset_name),
                        )
                        .child(
                            div()
                                .id("insp-viz-next")
                                .w(px(20.0))
                                .h(px(20.0))
                                .rounded(px(999.0))
                                .hover(|s| s.bg(rgba(0xffffff20)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.milkdrop_engine.next_preset(1.0);
                                    cx.notify();
                                }))
                                .child(icons::icon(icons::CHEVRON_RIGHT, 12.0, rgb(0xffffff))),
                        )
                        .child(
                            div()
                                .id("insp-viz-rand")
                                .w(px(20.0))
                                .h(px(20.0))
                                .rounded(px(999.0))
                                .hover(|s| s.bg(rgba(0xffffff20)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.milkdrop_engine.random_preset(1.5);
                                    cx.notify();
                                }))
                                .child(icons::icon(icons::SHUFFLE, 11.0, rgb(0xffffff))),
                        ),
                );
            Some(viz_card.into_any_element())
        }
    };

    body_stack = body_stack
        .child(card_switcher)
        .when_some(active_side_card, |d, c| d.child(c));

    let cycle_btn = div()
        .id("insp-card-cycle")
        .absolute()
        .top(px(8.0))
        .left(px(8.0))
        .w(px(32.0))
        .h(px(32.0))
        .rounded(px(999.0))
        .bg(if side_card_view != crate::app::SideCardView::Info {
            rgba(0xffffffd8)
        } else {
            rgba(0x0000008c)
        })
        .border_1()
        .border_color(rgba(0xffffff28))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.opacity(0.92))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, _, cx| {
            this.side_card_auto_select_track_id = None;
            this.side_card_view = match this.side_card_view {
                crate::app::SideCardView::Info => crate::app::SideCardView::Lyrics,
                crate::app::SideCardView::Lyrics => crate::app::SideCardView::Visualization,
                crate::app::SideCardView::Visualization => crate::app::SideCardView::Info,
            };
            cx.notify();
        }))
        .child(icons::icon(
            match side_card_view {
                crate::app::SideCardView::Info => icons::SLIDERS,
                crate::app::SideCardView::Lyrics => icons::MIC,
                crate::app::SideCardView::Visualization => icons::WAVEFORM,
            },
            14.0,
            if side_card_view != crate::app::SideCardView::Info {
                rgb(0x0d0d12)
            } else {
                rgb(0xffffff)
            },
        ));

    if fx {
        let hero_h = 300.0;
        let hero_cover: AnyElement = if let Some(ref assets) = backdrop_assets {
            img(assets.hero_masked.clone())
                .w_full()
                .h(px(hero_h))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            artwork_box_with_source(art.as_deref(), Some(file_path.as_str()), 308.0, 0.0, app.current_dominant, p)
        };

        let mut container = div()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .bg(inspector_backdrop(app.displayed_dominant, p, true));

        if let Some(ref assets) = backdrop_assets {
            container = container.child(
                img(assets.mesh.clone())
                    .absolute()
                    .inset_0()
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Fill),
            );
        }

        container
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(gpui::linear_gradient(
                        180.0,
                        gpui::linear_color_stop(rgba(0x0000000f), 0.0),
                        gpui::linear_color_stop(rgba(0x0000004d), 0.90),
                    )),
            )
            .child(
                div()
                    .id("insp-details-scroll")
                    .track_scroll(&app.insp_details_scroll)
                    .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
                        if this
                            .insp_details_smooth
                            .handle_wheel(ev, &this.insp_details_scroll, window)
                        {
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .relative()
                    .size_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("insp-hero-cover")
                            .relative()
                            .w_full()
                            .h(px(hero_h))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                                if ev.click_count() >= 2 {
                                    this.toggle_like(track_idx, cx);
                                }
                            }))
                            .child(hero_cover)
                            .child(cycle_btn),
                    )
                    .child(
                        div()
                            .mt(px(-48.0))
                            .px(px(16.0))
                            .pb(px(if app.settings.player_bar_surface != "off" { 104.0 } else { 24.0 }))
                            .flex()
                            .flex_col()
                            .child(body_stack),
                    ),
            )
            .into_any_element()
    } else {
        // Classic dark mode (matches Electron sidebar-details.png)
        div()
            .id("insp-details-scroll")
            .track_scroll(&app.insp_details_scroll)
            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
                if this
                    .insp_details_smooth
                    .handle_wheel(ev, &this.insp_details_scroll, window)
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(16.0))
            .pb(px(if app.settings.player_bar_surface != "off" { 104.0 } else { 16.0 }))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .id("insp-hero-cover-classic")
                    .relative()
                    .w_full()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        if ev.click_count() >= 2 {
                            this.toggle_like(track_idx, cx);
                        }
                    }))
                    .child(artwork_box_with_source(art.as_deref(), Some(file_path.as_str()), 274.0, 12.0, app.current_dominant, p))
                    .child(cycle_btn),
            )
            .child(body_stack)
            .into_any_element()
    }
}

#[inline]
fn meta_items_nonempty(n: usize) -> bool {
    n > 0
}

fn tag_input_row(
    label: &'static str,
    val: &str,
    active: bool,
    target: TextInputTarget,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let display = if active {
        format!("{val}|")
    } else if val.is_empty() {
        "—".into()
    } else {
        val.to_string()
    };
    div()
        .id(("tag-field", target as usize))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(8.0))
        .bg(rgba(0xffffff10))
        .border_1()
        .border_color(if active { p.accent } else { rgba(0xffffff1a) })
        .cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.input_target = target;
                this.text_selected_all = false;
                cx.notify();
            }),
        )
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .w(px(44.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::BOLD)
                .text_color(p.muted)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.0))
                .text_color(p.text)
                .truncate()
                .child(display),
        )
        .into_any_element()
}

#[allow(dead_code)]
fn render_inspector_lyrics(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    // Multi-provider source selector bar
    let mut providers_bar = div().flex().flex_row().flex_wrap().gap(px(4.0));
    for (idx, prov) in LyricsProvider::ALL.iter().enumerate() {
        let active = app.lyrics_provider == *prov;
        let prov_copy = *prov;
        providers_bar = providers_bar.child(
            pill_button(prov.label(), active, p)
                .id(("lyr-prov", idx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.request_online_lyrics(prov_copy, cx);
                })),
        );
    }
    providers_bar = providers_bar.child(
        div()
            .id("import-lrc-btn")
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(999.0))
            .bg(rgba(0xffffff16))
            .text_size(px(11.0))
            .text_color(p.text)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.import_lyrics_file(cx)))
            .child("Import .lrc"),
    );

    let offset_ms = app.settings.lyrics_offset_ms;
    let offset_bar = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .id("lyr-off-minus")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff16))
                        .text_size(px(11.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.adjust_lyrics_offset(-250, cx)))
                        .child("-250ms"),
                )
                .child(
                    div()
                        .id("lyr-off-reset")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(if offset_ms != 0 {
                            p.accent_dim
                        } else {
                            rgba(0xffffff10)
                        })
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if offset_ms != 0 { p.accent } else { p.muted })
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.reset_lyrics_offset(cx)))
                        .child(if offset_ms == 0 {
                            "0ms".into()
                        } else {
                            format!("{offset_ms:+}ms")
                        }),
                )
                .child(
                    div()
                        .id("lyr-off-plus")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff16))
                        .text_size(px(11.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.adjust_lyrics_offset(250, cx)))
                        .child("+250ms"),
                ),
        )
        .child(
            div()
                .id("insp-clear-lyr-cache")
                .text_size(px(11.0))
                .text_color(p.muted)
                .hover(move |s| s.text_color(p.red))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.clear_lyrics_cache(cx)))
                .child("Clear Cache"),
        );

    let Some(ref doc) = app.current_lyrics else {
        return div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(providers_bar)
            .child(offset_bar)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(p.muted)
                            .child(if app.lyrics_loading {
                                format!("Searching {}…", app.lyrics_provider.label())
                            } else {
                                "No lyrics loaded for this track.".into()
                            }),
                    )
                    .when(app.current_track().is_some() && !app.lyrics_loading, |d| {
                        d.child(
                            div()
                                .id("fetch-auto-lyrics-btn")
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.request_online_lyrics(LyricsProvider::Auto, cx);
                                }))
                                .child("Fetch Synced Lyrics"),
                        )
                    }),
            )
            .into_any_element();
    };

    let active = active_line_index(doc, app.effective_lyrics_position());
    let mut col = div()
        .id("insp-lyrics-scroll")
        .track_scroll(&app.insp_lyrics_scroll)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(providers_bar)
        .child(
            div()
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
                                .text_color(p.accent)
                                .child(format!(
                                    "{} · {}",
                                    doc.source.to_uppercase(),
                                    if doc.word_synced {
                                        "WORD SYNC"
                                    } else if doc.synced {
                                        "SYNCED"
                                    } else {
                                        "PLAIN"
                                    }
                                )),
                        )
                        .child(
                            div()
                                .id("expand-lyrics-fs")
                                .text_size(px(11.0))
                                .text_color(p.muted)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.fullscreen = FullscreenMode::Lyrics;
                                    cx.notify();
                                }))
                                .child("Expand ⤢"),
                        ),
                )
                .child(offset_bar),
        );

    for (idx, line) in doc.lines.iter().enumerate() {
        let is_active = active == Some(idx);
        let seek_time = line.time_secs;
        let text = line.text.clone();
        col = col.child(
            div()
                .id(("lyr-line", idx))
                .py(px(2.0))
                .text_size(if is_active { px(16.0) } else { px(13.0) })
                .font_weight(if is_active {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if is_active {
                    rgb(0xffffff)
                } else {
                    rgba(0xffffff78)
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(t) = seek_time {
                        this.audio.seek(t);
                        cx.notify();
                    }
                }))
                .child(text),
        );
    }

    col.into_any_element()
}

fn render_inspector_queue(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let floating_bar = app.settings.player_bar_surface != "off";
    let upcoming = app.queue.upcoming();
    let total_upcoming = upcoming.len();
    let mut col = div()
        .id("insp-queue-scroll")
        .track_scroll(&app.insp_queue_scroll)
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            if this
                .insp_queue_smooth
                .handle_wheel(ev, &this.insp_queue_scroll, window)
            {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .pb(px(if floating_bar { 104.0 } else { 16.0 }))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .pb(px(8.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.muted)
                        .child(format!("UP NEXT ({total_upcoming})")),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .when(app.queue.queue_len() > 0, |d| {
                            d.child(
                                div()
                                    .id("save-queue-pl-btn")
                                    .text_size(px(11.0))
                                    .text_color(p.accent)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_queue_as_playlist(cx);
                                    }))
                                    .child("+ Save"),
                            )
                        })
                        .when(!upcoming.is_empty(), |d| {
                            d.child(
                                div()
                                    .id("clear-queue-btn")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.queue.clear();
                                        this.sync_remote_queue_and_lyrics();
                                        cx.notify();
                                    }))
                                    .child(icons::icon(icons::CLOSE, 13.5, p.muted)),
                            )
                        }),
                ),
        );

    // Highlighted currently-playing row at top (matches Electron 14_right_queue.png)
    if let Some(cur_idx) = app.current_track_index {
        if let Some(cur) = app.library.tracks.get(cur_idx) {
            let tint = accent_color_for_index(cur_idx);
            col = col.child(
                div()
                    .px(px(8.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(p.accent_dim)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(16.0))
                            .flex()
                            .justify_center()
                            .child(icons::icon(icons::PLAY, 10.5, p.accent)),
                    )
                    .child(artwork_box(cur.artwork_path.as_deref(), 34.0, 5.0, tint, p))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent)
                                    .truncate()
                                    .child(cur.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(cur.artist.clone()),
                            ),
                    ),
            );
        }
    }

    if upcoming.is_empty() {
        return col
            .child(
                div()
                    .pt(px(24.0))
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child("Queue is empty. Play a song or album to fill Up Next."),
            )
            .into_any_element();
    }

    for (offset, track_idx) in upcoming.into_iter().take(200).enumerate() {
        let Some(t) = app.library.tracks.get(track_idx) else {
            continue;
        };
        let title = t.title.clone();
        let artist = t.artist.clone();
        let art = t.artwork_path.clone();
        let tint = accent_color_for_index(track_idx);

        col = col.child(
            div()
                .id(("q-row", offset))
                .px(px(8.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .hover(move |s| s.bg(p.surface2))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(ti) = this.queue.jump_to_upcoming(offset) {
                        this.start_track_index(ti, cx);
                    }
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(16.0))
                        .text_size(px(11.0))
                        .text_color(p.muted2)
                        .text_right()
                        .child(format!("{}", offset + 2)),
                )
                .child(artwork_box(art.as_deref(), 34.0, 5.0, tint, p))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text)
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.muted)
                                .truncate()
                                .child(artist),
                        ),
                )
                .child(
                    div()
                        .id(("q-rm", offset))
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(p.surface3))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.queue.remove_upcoming(offset);
                                this.sync_remote_queue_and_lyrics();
                                cx.notify();
                            }),
                        )
                        .child(icons::icon(icons::CLOSE, 11.5, p.muted2)),
                ),
        );
    }

    col.into_any_element()
}

fn render_player_bar(app: &LokalApp, p: ThemePalette, cx: &mut Context<LokalApp>) -> AnyElement {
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
    let is_playing = app.snapshot.status == PlaybackStatus::Playing;
    let max_vol = app.settings.max_volume();
    let raw_vol = if app.snapshot.muted {
        0.0
    } else {
        app.snapshot.volume.clamp(0.0, max_vol)
    };
    let vol_ratio = (raw_vol / max_vol).clamp(0.0, 1.0);
    let vol_pct = (raw_vol * 100.0).round() as u32;
    let sleep_rem = app.sleep_timer_remaining_secs();

    let (title, artist, art, audio_path, tier, liked, track_idx_opt) = if let Some(ref st) = app.active_station {
        let live = app.radio_now_playing.get(&st.id);
        let t = live
            .map(|n| n.title.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(st.name.as_str())
            .to_string();
        let a = match live.map(|n| n.artist.trim()).filter(|s| !s.is_empty()) {
            Some(art_name) => format!("{art_name} · {}", st.name),
            None => format!("LIVE RADIO · {}", st.name),
        };
        let cov = live
            .and_then(|n| n.cover_url.clone())
            .or_else(|| st.favicon.clone());
        (t, a, cov, None, None, false, None)
    } else if let Some(t) = app.current_track() {
        (
            t.title.clone(),
            t.artist.clone(),
            t.artwork_path.clone(),
            Some(t.file_path.clone()),
            Some(t.quality_tier),
            t.liked,
            app.current_track_index,
        )
    } else {
        (
            "No Track Playing".to_string(),
            "Choose a song to listen".to_string(),
            None,
            None,
            None,
            false,
            None,
        )
    };

    let floating_bar = app.settings.player_bar_surface != "off";
    div()
        .id("player-bar")
        .w_full()
        .h(px(if floating_bar { 80.0 } else { 76.0 }))
        .flex_shrink_0()
        .px(px(16.0))
        .when(floating_bar, |d| {
            d.rounded(px(16.0))
                .bg(rgba(0x111114f2))
                .border_1()
                .border_color(rgba(0xffffff22))
        })
        .when(!floating_bar, |d| {
            d.bg(p.surface).border_t_1().border_color(p.border)
        })
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        // Left: Artwork + Title/Artist/Quality + Like / Add to Playlist / Signal Path
        .child(
            div()
                .w(px(320.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .id("bar-art-fs")
                        .flex_shrink_0()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.current_track().is_some() || this.active_station.is_some() {
                                this.fullscreen = FullscreenMode::Player;
                                cx.notify();
                            }
                        }))
                        .child(artwork_box_with_source(art.as_deref(), audio_path.as_deref(), 48.0, 8.0, app.current_dominant, p)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .id("bar-track-title")
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .truncate()
                                .when_some(track_idx_opt, |d, tidx| {
                                    d.cursor_pointer()
                                        .hover(move |s| s.text_color(p.accent))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.navigate_to_track_album(tidx, cx);
                                        }))
                                })
                                .child(title),
                        )
                        .child({
                            if is_live {
                                div()
                                    .text_size(px(12.0))
                                    .text_color(p.accent)
                                    .truncate()
                                    .child(artist)
                                    .into_any_element()
                            } else {
                                let parts = lokal_core::artist_split::split_artist_credits(
                                    &artist,
                                    &app.settings.keep_comma_artists,
                                );
                                let mut row = div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(2.0))
                                    .overflow_hidden();
                                for (ai, part) in parts.iter().enumerate() {
                                    if ai > 0 {
                                        row = row.child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(p.muted2)
                                                .child(", "),
                                        );
                                    }
                                    let name_click = part.clone();
                                    row = row.child(
                                        div()
                                            .id(("bar-artist-link", ai))
                                            .text_size(px(11.0))
                                            .text_color(p.muted)
                                            .cursor_pointer()
                                            .hover(move |s| s.text_color(p.text))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.navigate_to_artist_name(&name_click, cx);
                                            }))
                                            .child(part.clone()),
                                    );
                                }
                                row.into_any_element()
                            }
                        })
                        .when_some(tier, |d, q| {
                            d.child(
                                div()
                                    .pt(px(2.0))
                                    .flex()
                                    .flex_row()
                                    .child(
                                        div()
                                            .id("bar-quality-pipeline-btn")
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_pipeline_modal = true;
                                                cx.notify();
                                            }))
                                            .child(quality_badge(q, p)),
                                    ),
                            )
                        }),
                )
                .when_some(track_idx_opt, |d, tidx| {
                    let burst = app.like_burst_progress();
                    d.child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .relative()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(burst > 0.0, |el| {
                                        el.child(
                                            div()
                                                .absolute()
                                                .child(crate::widgets::like_burst_dots(
                                                    burst, p.accent,
                                                )),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("bar-like-btn")
                                            .p(px(4.0))
                                            .rounded(px(8.0))
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(p.surface2))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.toggle_like(tidx, cx);
                                            }))
                                            .child(icons::icon(
                                                if liked {
                                                    icons::HEART_FILLED
                                                } else {
                                                    icons::HEART
                                                },
                                                15.0,
                                                if liked { p.accent } else { p.muted },
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .id("bar-add-pl-btn")
                                    .p(px(4.0))
                                    .rounded(px(8.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.surface2))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.inspector_open = true;
                                        this.inspector_tab = InspectorTab::Details;
                                        this.show_add_to_playlist = !this.show_add_to_playlist;
                                        this.save_settings();
                                        cx.notify();
                                    }))
                                    .child(icons::icon(icons::PLUS, 15.0, p.muted)),
                            )
                            .child(
                                div()
                                    .id("bar-signal-btn")
                                    .p(px(4.0))
                                    .rounded(px(8.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.surface2))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_pipeline_modal = true;
                                        cx.notify();
                                    }))
                                    .child(icons::icon(icons::WAVEFORM, 15.0, p.muted)),
                            ),
                    )
                }),
        )
        // Center: Clean Electron Transport + 4px Seekbar with White Thumb
        .child(
            div()
                .flex_1()
                .max_w(px(540.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(16.0))
                        .child(
                            div()
                                .id("btn-shuffle")
                                .p(px(4.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface2))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_shuffle(cx);
                                }))
                                .child(icons::icon(
                                    icons::SHUFFLE,
                                    15.0,
                                    if app.queue.shuffle { p.accent } else { p.muted },
                                )),
                        )
                        .child(
                            div()
                                .id("btn-prev")
                                .p(px(4.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface2))
                                .on_click(cx.listener(|this, _, _, cx| this.play_previous(cx)))
                                .child(icons::icon(icons::SKIP_BACK, 16.0, p.text)),
                        )
                        .child(
                            div()
                                .id("btn-play-pause")
                                .w(px(36.0))
                                .h(px(36.0))
                                .rounded_full()
                                .bg(if app.flow_active {
                                    crate::theme::flow_orb_gradient(p.accent)
                                } else {
                                    p.accent.into()
                                })
                                .hover(|s| s.opacity(0.92))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_play_pause(cx)))
                                .child(icons::icon(
                                    if is_playing { icons::PAUSE } else { icons::PLAY },
                                    16.0,
                                    if app.flow_active {
                                        rgb(0xffffff)
                                    } else {
                                        p.accent_fg
                                    },
                                )),
                        )
                        .child(
                            div()
                                .id("btn-next")
                                .p(px(4.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface2))
                                .on_click(cx.listener(|this, _, _, cx| this.play_next(true, cx)))
                                .child(icons::icon(icons::SKIP_FORWARD, 16.0, p.text)),
                        )
                        .child(
                            div()
                                .id("btn-repeat")
                                .p(px(4.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface2))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.queue.cycle_repeat();
                                    this.save_settings();
                                    cx.notify();
                                }))
                                .child(icons::icon(
                                    if app.queue.repeat == RepeatMode::One {
                                        icons::REPEAT_1
                                    } else {
                                        icons::REPEAT
                                    },
                                    15.0,
                                    if app.queue.repeat != RepeatMode::Off {
                                        p.accent
                                    } else {
                                        p.muted
                                    },
                                )),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .w(px(36.0))
                                .text_size(px(11.0))
                                .text_color(p.muted)
                                .text_right()
                                .child(format_duration(pos)),
                        )
                        .child(
                            div()
                                .id("player-seek-bar")
                                .relative()
                                .flex_1()
                                .h(px(14.0))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.dragging_seek = Some(false);
                                        this.seek_from_click(false, ev.position.x, cx);
                                    }),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(4.0))
                                        .rounded_full()
                                        .bg(p.surface3)
                                        .relative()
                                        .flex()
                                        .items_center()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui::relative(progress))
                                                .rounded_full()
                                                .bg(p.accent),
                                        )
                                        .child(
                                            div()
                                                .w(px(10.0))
                                                .h(px(10.0))
                                                .ml(px(-4.0))
                                                .rounded_full()
                                                .bg(rgb(0xffffff))
                                                .border_1()
                                                .border_color(rgba(0x00000044)),
                                        ),
                                )
                                .child(bounds_tracker(app.seek_bounds.clone())),
                        )
                        .child(
                            div()
                                .w(px(36.0))
                                .text_size(px(11.0))
                                .text_color(if is_live { p.accent } else { p.muted })
                                .child(if is_live {
                                    "LIVE".to_string()
                                } else {
                                    format_duration(dur)
                                }),
                        ),
                ),
        )
        // Right: Lyrics | EQ | Queue | Inspector | Cast | Fullscreen | Sleep | Volume
        .child(
            div()
                .w(px(320.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(12.0))
                .child(
                    div()
                        .id("bar-lyrics-btn")
                        .p(px(4.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.inspector_open && this.inspector_tab == InspectorTab::Lyrics {
                                this.inspector_open = false;
                            } else {
                                this.inspector_open = true;
                                this.inspector_tab = InspectorTab::Lyrics;
                            }
                            this.save_settings();
                            cx.notify();
                        }))
                        .child(icons::icon(
                            icons::MIC,
                            15.0,
                            if app.inspector_open && app.inspector_tab == InspectorTab::Lyrics {
                                p.accent
                            } else {
                                p.muted
                            },
                        )),
                )
                .child(
                    div()
                        .id("bar-eq-btn")
                        .p(px(4.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.navigate(NavPage::EngineEq, cx);
                        }))
                        .child(icons::icon(
                            icons::SLIDERS,
                            15.0,
                            if app.eq_enabled || app.page == NavPage::EngineEq {
                                p.accent
                            } else {
                                p.muted
                            },
                        )),
                )
                .child(
                    div()
                        .id("bar-queue-btn")
                        .p(px(4.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.inspector_open && this.inspector_tab == InspectorTab::Queue {
                                this.inspector_open = false;
                            } else {
                                this.inspector_open = true;
                                this.inspector_tab = InspectorTab::Queue;
                            }
                            this.save_settings();
                            cx.notify();
                        }))
                        .child(icons::icon(
                            icons::LIST_MUSIC,
                            15.0,
                            if app.inspector_open && app.inspector_tab == InspectorTab::Queue {
                                p.accent
                            } else {
                                p.muted
                            },
                        )),
                )
                .child(
                    div()
                        .id("bar-inspector-btn")
                        .p(px(4.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.inspector_open = !this.inspector_open;
                            this.save_settings();
                            cx.notify();
                        }))
                        .child(icons::icon(
                            icons::PANEL_RIGHT,
                            15.0,
                            if app.inspector_open { p.accent } else { p.muted },
                        )),
                )
                .child(
                    div()
                        .id("bar-cast-btn")
                        .p(px(4.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_devices_popover = !this.show_devices_popover;
                            cx.notify();
                        }))
                        .child(icons::icon(
                            icons::CAST,
                            15.0,
                            if app.show_devices_popover || app.page == NavPage::CastRemote {
                                p.accent
                            } else {
                                p.muted
                            },
                        )),
                )
                .child(
                    div()
                        .id("bar-fs-btn")
                        .p(px(4.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fullscreen = FullscreenMode::Player;
                            cx.notify();
                        }))
                        .child(icons::icon(icons::MAXIMIZE, 14.5, p.muted)),
                )
                .child(
                    div()
                        .id("bar-sleep-btn")
                        .px(px(if sleep_rem.is_some() { 6.0 } else { 4.0 }))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(if sleep_rem.is_some() {
                            p.accent_dim
                        } else {
                            rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .on_click(cx.listener(|this, _, _, cx| this.cycle_sleep_timer(cx)))
                        .child(icons::icon(
                            icons::MOON,
                            14.5,
                            if sleep_rem.is_some() { p.accent } else { p.muted },
                        ))
                        .when_some(sleep_rem, |d, s| {
                            d.child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent)
                                    .child(format!("{}:{:02}", s / 60, s % 60)),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("bar-mute-btn")
                                .p(px(4.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface2))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.audio.toggle_mute();
                                    this.snapshot = this.audio.snapshot();
                                    cx.notify();
                                }))
                                .child(icons::icon(
                                    if app.snapshot.muted || vol_ratio < 0.01 {
                                        icons::VOLUME_MUTE
                                    } else {
                                        icons::VOLUME
                                    },
                                    15.0,
                                    if app.snapshot.muted { p.red } else { p.text },
                                )),
                        )
                        .child(
                            div()
                                .id("player-vol-bar")
                                .relative()
                                .w(px(76.0))
                                .h(px(14.0))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.dragging_volume = Some(false);
                                        this.volume_from_click(false, ev.position.x, cx);
                                    }),
                                )
                                .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                                    let dy: f32 = ev.delta.pixel_delta(px(20.0)).y.into();
                                    if dy.abs() > 0.1 {
                                        let step = if dy > 0.0 { 0.04 } else { -0.04 };
                                        this.adjust_volume_delta(step, cx);
                                    }
                                }))
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(4.0))
                                        .rounded_full()
                                        .bg(p.surface3)
                                        .flex()
                                        .items_center()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui::relative(vol_ratio))
                                                .rounded_full()
                                                .bg(if vol_pct > 100 { p.orange } else { p.accent }),
                                        )
                                        .child(
                                            div()
                                                .w(px(10.0))
                                                .h(px(10.0))
                                                .ml(px(-4.0))
                                                .rounded_full()
                                                .bg(rgb(0xffffff))
                                                .border_1()
                                                .border_color(rgba(0x00000044)),
                                        ),
                                )
                                .child(bounds_tracker(app.vol_bounds.clone())),
                        ),
                ),
        )
        .into_any_element()
}

fn render_fullscreen(
    app: &mut LokalApp,
    window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    crate::fullscreen_views::render_fullscreen(app, window, cx)
}

fn render_music_video_overlay(
    app: &mut LokalApp,
    window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    crate::fullscreen_views::render_music_video_overlay(app, window, cx)
}

fn fs_mode_pill(
    label: &'static str,
    active: bool,
    target: FullscreenMode,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    div()
        .id(("fs-pill", target as usize))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(999.0))
        .bg(if active { p.accent } else { rgba(0xffffff1a) })
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if active { p.accent_fg } else { rgb(0xffffff) })
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.fullscreen = target;
            cx.notify();
        }))
        .child(label)
        .into_any_element()
}

fn meta_row(label: &'static str, value: String, p: ThemePalette) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xffffff77))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_right()
                .text_size(px(12.0))
                .text_color(p.text)
                .truncate()
                .child(value),
        )
        .into_any_element()
}

#[allow(dead_code)]
fn _keep_helper() {
    let _ = rgb_with_alpha(lokal_core::model::RgbColor::DEFAULT_ACCENT, 0.2);
}
