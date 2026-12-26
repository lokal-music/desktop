use crate::app::{FullscreenMode, InspectorTab, LokalApp, NavPage, TextInputTarget};
use crate::extra_pages;
use crate::pages;
use crate::icons;
use crate::theme::{
    ThemePalette, fullscreen_backdrop, inspector_backdrop, rgb_with_alpha,
};
use crate::wave3_pages;
use crate::widgets::{
    accent_color_for_index, artwork_box, bounds_tracker, pill_button, quality_badge, spectrum_bars,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, ScrollEvent,
    StatefulInteractiveElement, Styled, Window, div, px, rgb, rgba,
};
use lokal_core::lyrics::{LyricsProvider, active_line_index};
use lokal_core::model::{PlaybackStatus, RepeatMode, format_duration};

pub fn render_root(
    app: &mut LokalApp,
    window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let p = app.palette();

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
        NavPage::Online => wave3_pages::render_online(app, window, cx),
        NavPage::Recap => extra_pages::render_recap(app, window, cx),
        NavPage::Liked => pages::render_track_list_page(
            app,
            "LIKED SONGS".into(),
            format!("{} hearted tracks", app.library.stats.liked_count),
            false,
            None,
            window,
            cx,
        ),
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
            let name = app
                .playlists
                .iter()
                .find(|pl| &pl.id == pl_id)
                .map(|pl| pl.name.clone())
                .unwrap_or_else(|| "Playlist".into());
            pages::render_track_list_page(
                app,
                name.to_uppercase(),
                format!("{} tracks in playlist", app.filtered_tracks.len()),
                false,
                None,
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
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _ev: &MouseUpEvent, _, _| {
                this.dragging_seek = None;
                this.dragging_volume = None;
                this.dragging_eq_band = None;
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
        .child(render_top_bar(app, p, cx))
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
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .opacity(0.45 + 0.55 * app.page_fade_anim.clamp(0.0, 1.0))
                        .child(main_content),
                )
                .when(app.inspector_anim > 0.01, |d| d.child(render_inspector(app, p, cx))),
        )
        .child(render_player_bar(app, p, cx));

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
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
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
                .id("search-history-dropdown")
                .absolute()
                .top(px(50.0))
                .left(px(460.0))
                .w(px(380.0))
                .p(px(8.0))
                .rounded(px(12.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border2)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(hist),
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

    // Floating Right-Click Track Context Menu
    if app.context_menu.is_some() {
        shell = shell.child(render_context_menu(app, p, cx));
    }

    if let Some(msg) = app.active_toast() {
        shell = shell.child(
            div()
                .absolute()
                .top(px(58.0))
                .right(px(20.0))
                .px(px(14.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.accent)
                .text_size(px(12.0))
                .text_color(p.text)
                .child(msg.to_string()),
        );
    }

    shell.into_any_element()
}

fn render_top_bar(app: &LokalApp, p: ThemePalette, cx: &mut Context<LokalApp>) -> AnyElement {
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

    div()
        .h(px(42.0))
        .w_full()
        .px(px(14.0))
        .bg(p.surface)
        .border_b_1()
        .border_color(p.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        // Left: Minimal Electron wordmark + Settings + Downloads
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .w(px(210.0))
                .flex_shrink_0()
                .child(
                    div()
                        .mr(px(4.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.muted)
                        .child("LOKAL MUSIC"),
                )
                .child(
                    div()
                        .id("top-settings-btn")
                        .w(px(28.0))
                        .h(px(28.0))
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
                            15.0,
                            if app.page == NavPage::Settings { p.accent } else { p.muted },
                        )),
                )
                .child(
                    div()
                        .id("top-downloads-btn")
                        .px(px(6.0))
                        .h(px(28.0))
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
                            14.5,
                            if active_dl > 0 || app.show_downloads_popover { p.accent } else { p.muted },
                        ))
                        .when(active_dl > 0, |d| {
                            d.child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.accent)
                                    .child(format!("{active_dl}")),
                            )
                        }),
                ),
        )
        // Center: Home circle + clean omnibox with inline Flow button + Cast + Link
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("top-home-btn")
                        .w(px(30.0))
                        .h(px(30.0))
                        .rounded_full()
                        .bg(if app.page == NavPage::Home { p.surface3 } else { p.surface2 })
                        .border_1()
                        .border_color(p.border)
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
                        .w(px(420.0))
                        .h(px(30.0))
                        .pl(px(12.0))
                        .pr(px(6.0))
                        .rounded_full()
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if search_focused { p.accent } else { p.border })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.input_target = TextInputTarget::GlobalSearch;
                                this.show_search_history = true;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
                        .child(icons::icon(icons::SEARCH, 13.5, p.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.0))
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
                                    .child(icons::icon(icons::CLOSE, 11.0, p.muted)),
                            )
                        })
                        .child(div().w(px(1.0)).h(px(16.0)).bg(p.border))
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
                                    13.0,
                                    if app.flow_active { p.accent } else { p.muted },
                                )),
                        ),
                )
                .child(
                    div()
                        .id("top-cast-btn")
                        .w(px(28.0))
                        .h(px(28.0))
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
                            14.5,
                            if app.page == NavPage::CastRemote { p.accent } else { p.muted },
                        )),
                )
                .child(
                    div()
                        .id("top-devices-popover-btn")
                        .px(px(6.0))
                        .h(px(28.0))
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
                            14.5,
                            if remote_on || app.show_devices_popover {
                                p.accent
                            } else {
                                p.muted
                            },
                        ))
                        .when(connected_n > 0, |d| {
                            d.child(
                                div()
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.accent)
                                    .child(format!("{connected_n}")),
                            )
                        }),
                ),
        )
        // Right: Quiet Discord icon balancing the 3-column Electron header
        .child(
            div()
                .w(px(210.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(
                    div()
                        .id("top-discord-btn")
                        .w(px(28.0))
                        .h(px(28.0))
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
                        .child(icons::icon(icons::DISCORD, 15.0, p.muted)),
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

    let mut conn_list = div().flex().flex_col().gap(px(5.0));
    if connected.is_empty() {
        conn_list = conn_list.child(
            div()
                .text_size(px(11.5))
                .text_color(p.muted)
                .child("No phones or browsers connected yet."),
        );
    } else {
        for dev in connected.iter().take(6) {
            conn_list = conn_list.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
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
                            .text_size(px(10.5))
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
                        .px(px(11.0))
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
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(10.0))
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
                            .px(px(9.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(p.surface3)
                            .text_size(px(10.5))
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
                    .px(px(10.0))
                    .py(px(6.0))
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
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted2)
                        .child(format!("CONNECTED DEVICES ({})", connected.len())),
                )
                .child(conn_list),
        )
        .child(
            div()
                .id("pop-open-cast-page")
                .py(px(7.0))
                .rounded(px(9.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.border)
                .hover(move |s| s.bg(p.surface3))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.5))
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
            .px(px(11.0))
            .py(px(7.0))
            .rounded(px(7.0))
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
        .p(px(6.0))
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
        .child(div().h(px(1.0)).my(px(3.0)).bg(p.border))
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
        .child(div().h(px(1.0)).my(px(3.0)).bg(p.border))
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
    let primary_nav: [(&'static [u8], &'static str, NavPage); 8] = [
        (icons::HOME, "Home", NavPage::Home),
        (icons::LIBRARY, "Library", NavPage::Library),
        (icons::BAR_CHART, "Recap", NavPage::Recap),
        (icons::DISC, "Albums", NavPage::Albums),
        (icons::TAGS, "Genres", NavPage::Genres),
        (icons::RADIO, "Stations", NavPage::Radio),
        (icons::USERS, "Artists", NavPage::Artists),
        (icons::WAVEFORM, "Quality", NavPage::AudioQuality),
    ];

    let mut nav_col = div().flex().flex_col().gap(px(2.0));
    // Brand row: CD mark + LOKAL + collapse icon
    nav_col = nav_col.child(
        div()
            .px(px(if collapsed { 0.0 } else { 8.0 }))
            .pb(px(10.0))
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
                                .text_size(px(13.5))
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
                    .rounded(px(6.0))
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

    for (idx, (svg_icon, label, page)) in primary_nav.into_iter().enumerate() {
        let active = app.page == page
            || (page == NavPage::Artists && matches!(app.page, NavPage::ArtistDetail(_)))
            || (page == NavPage::Albums && matches!(app.page, NavPage::AlbumDetail(_)))
            || (page == NavPage::Genres && matches!(app.page, NavPage::GenreDetail(_)));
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
                .gap(px(11.0))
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

    let mut pl_col = div()
        .id("sidebar-playlists-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.0));

    // Liked Songs
    let liked_active = app.page == NavPage::Liked;
    pl_col = pl_col.child(
        div()
            .id("nav-liked-songs")
            .px(px(8.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(if liked_active { p.accent_dim } else { rgba(0x00000000) })
            .hover(move |s| s.bg(if liked_active { p.accent_dim } else { p.surface2 }))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.navigate(NavPage::Liked, cx)))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(6.0))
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
                    .text_size(px(12.5))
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
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.accent)
                .text_size(px(11.5))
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
        pl_col = pl_col.child(
            div()
                .id(("nav-pl", idx))
                .px(px(8.0))
                .py(px(5.0))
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
                .gap(px(10.0))
                .child(artwork_box(pl.cover_path.as_deref(), 28.0, 5.0, tint, p))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(if active { p.accent } else { p.muted })
                        .truncate()
                        .child(name),
                ),
        );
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
                        .px(px(6.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(10.5))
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
                                        .rounded(px(6.0))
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
                                        .rounded(px(6.0))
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
                                        .rounded(px(6.0))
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
                            .px(px(9.0))
                            .rounded(px(7.0))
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

fn render_inspector(app: &mut LokalApp, p: ThemePalette, cx: &mut Context<LokalApp>) -> AnyElement {
    let tabs: [(&'static str, InspectorTab); 3] = [
        ("DETAILS", InspectorTab::Details),
        ("LYRICS", InspectorTab::Lyrics),
        ("QUEUE", InspectorTab::Queue),
    ];

    let mut tab_bar = div().flex().flex_row().items_center().gap(px(4.0));
    for (idx, (label, tab)) in tabs.into_iter().enumerate() {
        let active = app.inspector_tab == tab;
        tab_bar = tab_bar.child(
            div()
                .id(("insp-tab", idx))
                .px(px(11.0))
                .py(px(5.0))
                .rounded(px(7.0))
                .bg(if active { p.accent } else { rgba(0x00000033) })
                .text_size(px(10.5))
                .font_weight(FontWeight::BOLD)
                .text_color(if active { p.accent_fg } else { p.muted })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.inspector_tab = tab;
                    cx.notify();
                }))
                .child(label),
        );
    }

    let body: AnyElement = match app.inspector_tab {
        InspectorTab::Details => render_inspector_details(app, p, cx),
        InspectorTab::Lyrics => crate::lyrics_view::render_apple_lyrics(app, p, false, cx),
        InspectorTab::Queue => render_inspector_queue(app, p, cx),
    };

    div()
        .w(px((312.0 * app.inspector_anim).round()))
        .flex_shrink_0()
        .h_full()
        .overflow_hidden()
        .opacity(app.inspector_anim.clamp(0.0, 1.0))
        .border_l_1()
        .border_color(p.border)
        .bg(inspector_backdrop(
            app.displayed_dominant,
            p,
            app.settings.dynamic_backdrop,
        ))
        .px(px(16.0))
        .pt(px(14.0))
        .pb(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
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
                        .rounded(px(6.0))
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
        .child(body)
        .into_any_element()
}

fn render_inspector_details(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    if let Some(ref st) = app.active_station {
        if !app.editing_tags {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(artwork_box(None, 274.0, 14.0, app.current_dominant, p))
                .child(
                    div()
                        .px(px(9.0))
                        .py(px(3.0))
                        .rounded(px(999.0))
                        .bg(p.accent)
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent_fg)
                        .child("● LIVE INTERNET RADIO"),
                )
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child(st.name.clone()),
                )
                .child(
                    div()
                        .p(px(12.0))
                        .rounded(px(12.0))
                        .bg(rgba(0x00000048))
                        .border_1()
                        .border_color(rgba(0xffffff16))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(meta_row("COUNTRY", st.country.clone(), p))
                        .child(meta_row("CODEC", format!("{} · {} kbps", st.codec, st.bitrate), p))
                        .child(meta_row("TAGS", st.tags.clone(), p)),
                )
                .into_any_element();
        }
    }

    // Show target track (either the one being tag-edited from context menu, or currently playing track)
    let display_idx = if app.editing_tags {
        app.editing_tags_track_idx.or(app.current_track_index)
    } else {
        app.current_track_index
    };
    let Some(track_idx) = display_idx else {
        return div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .child(div().text_size(px(13.0)).text_color(p.muted).child("Nothing playing yet"))
            .child(div().text_size(px(11.5)).text_color(p.muted2).child("Select any track to start listening."))
            .into_any_element();
    };
    let Some(track) = app.library.tracks.get(track_idx) else {
        return div().into_any_element();
    };

    let art = track.artwork_path.clone();
    let title = track.title.clone();
    let artist = track.artist.clone();
    let album = track.album.clone();
    let year = track.year.map(|y| y.to_string()).unwrap_or_else(|| "—".into());
    let genre = track.genre.clone().unwrap_or_else(|| "—".into());
    let fmt = track.format_summary();
    let plays = track.play_count.to_string();
    let liked = track.liked;
    let tier = track.quality_tier;

    let mut details = div()
        .id("insp-details-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(artwork_box(art.as_deref(), 274.0, 14.0, app.current_dominant, p))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(17.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgba(0xffffffb8))
                        .child(artist),
                )
                .child(div().pt(px(4.0)).flex().child(quality_badge(tier, p))),
        )
        // Quick action buttons
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .child(
                    div()
                        .id("insp-like-action")
                        .flex_1()
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff16))
                        .border_1()
                        .border_color(rgba(0xffffff1e))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.5))
                        .text_color(if liked { p.accent } else { p.text })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_like(track_idx, cx)))
                        .child(if liked { "♥ Liked" } else { "♡ Like" }),
                )
                .child(
                    div()
                        .id("insp-addpl-action")
                        .flex_1()
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff16))
                        .border_1()
                        .border_color(rgba(0xffffff1e))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.5))
                        .text_color(if app.show_add_to_playlist { p.accent } else { p.text })
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_add_to_playlist = !this.show_add_to_playlist;
                            cx.notify();
                        }))
                        .child("+ List"),
                )
                .child(
                    div()
                        .id("insp-edittag-action")
                        .flex_1()
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff16))
                        .border_1()
                        .border_color(rgba(0xffffff1e))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.5))
                        .text_color(if app.editing_tags { p.accent } else { p.text })
                        .cursor_pointer()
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
                        .child("✎ Tags"),
                )
                .child(
                    div()
                        .id("insp-fs-action")
                        .flex_1()
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff16))
                        .border_1()
                        .border_color(rgba(0xffffff1e))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.5))
                        .text_color(p.text)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fullscreen = FullscreenMode::Player;
                            cx.notify();
                        }))
                        .child("⤢ Full"),
                ),
        );

    // Inline Add-to-Playlist picker
    if app.show_add_to_playlist {
        let mut pl_pick = div()
            .p(px(10.0))
            .rounded(px(10.0))
            .bg(rgba(0x00000066))
            .border_1()
            .border_color(p.accent)
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .text_size(px(10.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.accent)
                    .child("ADD TO PLAYLIST"),
            );
        if app.playlists.is_empty() {
            pl_pick = pl_pick.child(
                div()
                    .text_size(px(11.5))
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
                        .py(px(5.0))
                        .rounded(px(6.0))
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
        details = details.child(pl_pick);
    }

    // Inline On-Disk Metadata Tag Editor (works for ANY track via lofty + lokal.db!)
    if app.editing_tags {
        details = details.child(
            div()
                .p(px(12.0))
                .rounded(px(12.0))
                .bg(rgba(0x00000066))
                .border_1()
                .border_color(p.accent)
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(
                    div()
                        .text_size(px(10.0))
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
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("save-tags-btn")
                                .flex_1()
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(p.accent)
                                .text_size(px(11.5))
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
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(rgba(0xffffff18))
                                .text_size(px(11.5))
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

    // Metadata Card
    details = details.child(
        div()
            .p(px(12.0))
            .rounded(px(12.0))
            .bg(rgba(0x00000048))
            .border_1()
            .border_color(rgba(0xffffff16))
            .flex()
            .flex_col()
            .gap(px(7.0))
            .child(meta_row("ALBUM", album, p))
            .child(meta_row("YEAR", year, p))
            .child(meta_row("GENRE", genre, p))
            .child(meta_row("FORMAT", fmt, p))
            .child(meta_row("PLAYS", plays, p)),
    );

    details.into_any_element()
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
        .py(px(5.0))
        .rounded(px(7.0))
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
                .text_size(px(10.0))
                .font_weight(FontWeight::BOLD)
                .text_color(p.muted)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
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
            .px(px(9.0))
            .py(px(4.0))
            .rounded(px(999.0))
            .bg(rgba(0xffffff16))
            .text_size(px(10.5))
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
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .bg(rgba(0xffffff16))
                        .text_size(px(10.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.adjust_lyrics_offset(-250, cx)))
                        .child("-250ms"),
                )
                .child(
                    div()
                        .id("lyr-off-reset")
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .bg(if offset_ms != 0 {
                            p.accent_dim
                        } else {
                            rgba(0xffffff10)
                        })
                        .text_size(px(10.0))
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
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .bg(rgba(0xffffff16))
                        .text_size(px(10.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.adjust_lyrics_offset(250, cx)))
                        .child("+250ms"),
                ),
        )
        .child(
            div()
                .id("insp-clear-lyr-cache")
                .text_size(px(10.0))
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
            .gap(px(10.0))
            .child(providers_bar)
            .child(offset_bar)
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
                                .px(px(14.0))
                                .py(px(8.0))
                                .rounded(px(9.0))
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
        .gap(px(10.0))
        .child(providers_bar)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(10.0))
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
                .py(px(2.5))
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
    let upcoming = app.queue.upcoming();
    let total_upcoming = upcoming.len();
    let mut col = div()
        .id("insp-queue-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(6.0))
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
                        .text_color(p.muted)
                        .child(format!("UP NEXT ({total_upcoming})")),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(10.0))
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
                                    .child("+ Save List"),
                            )
                        })
                        .when(!upcoming.is_empty(), |d| {
                            d.child(
                                div()
                                    .id("clear-queue-btn")
                                    .text_size(px(11.0))
                                    .text_color(p.muted)
                                    .hover(move |s| s.text_color(p.red))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.queue.clear();
                                        this.sync_remote_queue_and_lyrics();
                                        cx.notify();
                                    }))
                                    .child("Clear"),
                            )
                        }),
                ),
        );

    if upcoming.is_empty() {
        return col
            .child(
                div()
                    .pt(px(24.0))
                    .text_size(px(12.5))
                    .text_color(p.muted)
                    .child("Queue is empty. Play an album, right-click a track, or click +Q."),
            )
            .into_any_element();
    }

    let shown_count = total_upcoming.min(250);
    for (offset, track_idx) in upcoming.into_iter().take(250).enumerate() {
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
                .p(px(7.0))
                .rounded(px(9.0))
                .bg(rgba(0x00000038))
                .hover(|s| s.bg(rgba(0xffffff1a)))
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
                .child(artwork_box(art.as_deref(), 32.0, 6.0, tint, p))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text)
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(p.muted)
                                .truncate()
                                .child(artist),
                        ),
                )
                .when(offset > 0, |d| {
                    d.child(
                        div()
                            .id(("q-up", offset))
                            .px(px(3.0))
                            .text_size(px(10.0))
                            .text_color(p.muted2)
                            .hover(move |s| s.text_color(p.accent))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.queue_move_upcoming(offset, offset - 1, cx);
                                }),
                            )
                            .child("▲"),
                    )
                })
                .when(offset + 1 < shown_count, |d| {
                    d.child(
                        div()
                            .id(("q-dn", offset))
                            .px(px(3.0))
                            .text_size(px(10.0))
                            .text_color(p.muted2)
                            .hover(move |s| s.text_color(p.accent))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.queue_move_upcoming(offset, offset + 1, cx);
                                }),
                            )
                            .child("▼"),
                    )
                })
                .child(
                    div()
                        .id(("q-rm", offset))
                        .px(px(4.0))
                        .text_size(px(11.0))
                        .text_color(p.muted2)
                        .hover(move |s| s.text_color(p.red))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.queue.remove_upcoming(offset);
                                this.sync_remote_queue_and_lyrics();
                                cx.notify();
                            }),
                        )
                        .child("✕"),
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

    let (title, artist, art, tier, liked, track_idx_opt) = if let Some(ref st) = app.active_station {
        (
            st.name.clone(),
            format!("LIVE RADIO · {}", st.country),
            None,
            None,
            false,
            None,
        )
    } else if let Some(t) = app.current_track() {
        (
            t.title.clone(),
            t.artist.clone(),
            t.artwork_path.clone(),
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
            false,
            None,
        )
    };

    div()
        .id("player-bar")
        .w_full()
        .h(px(76.0))
        .flex_shrink_0()
        .px(px(16.0))
        .bg(p.surface)
        .border_t_1()
        .border_color(p.border)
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
                        .child(artwork_box(art.as_deref(), 48.0, 6.0, app.current_dominant, p)),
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
                                    .text_size(px(11.5))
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
                                    .pt(px(1.0))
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
                                            .rounded(px(6.0))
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
                                    .rounded(px(6.0))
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
                                    .rounded(px(6.0))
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
                .gap(px(5.0))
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
                                .rounded(px(6.0))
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
                                .rounded(px(6.0))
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
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface2))
                                .on_click(cx.listener(|this, _, _, cx| this.play_next(true, cx)))
                                .child(icons::icon(icons::SKIP_FORWARD, 16.0, p.text)),
                        )
                        .child(
                            div()
                                .id("btn-repeat")
                                .p(px(4.0))
                                .rounded(px(6.0))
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
                        .gap(px(10.0))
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
                                                .ml(px(-5.0))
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
                .gap(px(10.0))
                .child(
                    div()
                        .id("bar-lyrics-btn")
                        .p(px(4.0))
                        .rounded(px(6.0))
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
                        .rounded(px(6.0))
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
                        .rounded(px(6.0))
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
                        .rounded(px(6.0))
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
                        .rounded(px(6.0))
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
                        .rounded(px(6.0))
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
                        .rounded(px(6.0))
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
                                    .text_size(px(10.0))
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
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("bar-mute-btn")
                                .p(px(4.0))
                                .rounded(px(6.0))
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
                                                .ml(px(-5.0))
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
    _window: &mut Window,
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

    let (title, artist, album, art) = if let Some(ref st) = app.active_station {
        (
            st.name.clone(),
            format!("LIVE RADIO · {}", st.country),
            st.tags.clone(),
            None,
        )
    } else if let Some(t) = app.current_track() {
        (
            t.title.clone(),
            t.artist.clone(),
            t.album.clone(),
            t.artwork_path.clone(),
        )
    } else {
        (
            "No Track Playing".into(),
            "Select a song from Library".into(),
            String::new(),
            None,
        )
    };

    let center_stage: AnyElement = match mode {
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
        FullscreenMode::Lyrics => div()
            .flex_1()
            .w_full()
            .max_w(px(900.0))
            .min_h_0()
            .flex()
            .flex_col()
            .child(crate::lyrics_view::render_apple_lyrics(app, p, true, cx))
            .into_any_element(),
        FullscreenMode::Player | FullscreenMode::None => {
            if app.fs_split_lyrics {
                div()
                    .flex_1()
                    .w_full()
                    .max_w(px(1180.0))
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(36.0))
                    .child(
                        div()
                            .w(px(380.0))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(18.0))
                            .child(artwork_box(art.as_deref(), 320.0, 22.0, app.current_dominant, p))
                            .when(app.settings.fullscreen_track_details, |d| {
                                d.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .font_family(crate::theme::FONT_DISPLAY)
                                                .text_size(px(24.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0xffffff))
                                                .child(title.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(14.5))
                                                .text_color(rgba(0xffffffbb))
                                                .child(artist.clone()),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(crate::lyrics_view::render_apple_lyrics(app, p, true, cx)),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(22.0))
                    .child(artwork_box(art.as_deref(), 360.0, 22.0, app.current_dominant, p))
                    .when(app.settings.fullscreen_track_details, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .font_family(crate::theme::FONT_DISPLAY)
                                        .text_size(px(28.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xffffff))
                                        .child(title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(16.0))
                                        .text_color(rgba(0xffffffbb))
                                        .child(artist.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(rgba(0xffffff77))
                                        .child(album.clone()),
                                ),
                        )
                    })
                    .child(spectrum_bars(&app.snapshot.spectrum, p.accent, 6.0, 44.0, 3.0))
                    .into_any_element()
            }
        }
    };

    let chrome_visible = app.fullscreen_chrome_visible();
    let max_vol = app.settings.max_volume();
    let vol_ratio = if app.snapshot.muted { 0.0 } else { (app.snapshot.volume / max_vol).clamp(0.0, 1.0) };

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
        .px(px(36.0))
        .py(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        // Top Bar (auto-hides after 3000ms idle)
        .when(chrome_visible, |root| {
            root.child(
                div()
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
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(999.0))
                                    .bg(rgba(0xffffff1a))
                                    .border_1()
                                    .border_color(rgba(0xffffff28))
                                    .text_size(px(12.0))
                                    .text_color(rgb(0xffffff))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fullscreen = FullscreenMode::None;
                                        cx.notify();
                                    }))
                                    .child("✕ Close (Esc)"),
                            )
                            .child(fs_mode_pill(
                                "◎ Player",
                                mode == FullscreenMode::Player && !app.fs_split_lyrics,
                                FullscreenMode::Player,
                                p,
                                cx,
                            ))
                            .child(
                                div()
                                    .id("fs-split-btn")
                                    .px(px(13.0))
                                    .py(px(7.0))
                                    .rounded(px(999.0))
                                    .bg(if mode == FullscreenMode::Player && app.fs_split_lyrics { p.accent } else { rgba(0xffffff1a) })
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if mode == FullscreenMode::Player && app.fs_split_lyrics { p.accent_fg } else { rgb(0xffffff) })
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fullscreen = FullscreenMode::Player;
                                        this.fs_split_lyrics = !this.fs_split_lyrics;
                                        cx.notify();
                                    }))
                                    .child("⧉ Split"),
                            )
                            .child(fs_mode_pill(
                                "♪ Lyrics",
                                mode == FullscreenMode::Lyrics,
                                FullscreenMode::Lyrics,
                                p,
                                cx,
                            ))
                            .child(fs_mode_pill(
                                "◈ Visualizer",
                                mode == FullscreenMode::Visualizer,
                                FullscreenMode::Visualizer,
                                p,
                                cx,
                            ))
                            .child(
                                div()
                                    .id("fs-mv-btn")
                                    .px(px(11.0))
                                    .py(px(7.0))
                                    .rounded(px(999.0))
                                    .bg(if app.active_music_video.is_some() { p.accent_dim } else { rgba(0xffffff1a) })
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if app.active_music_video.is_some() { p.accent } else { rgb(0xffffff) })
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.find_official_music_video(cx);
                                    }))
                                    .child(if app.active_music_video.is_some() { "▸ Open Video" } else { "▸ Video" }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .when(app.active_canvas_url.is_some(), |d| {
                                d.child(
                                    div()
                                        .px(px(9.0))
                                        .py(px(3.0))
                                        .rounded(px(999.0))
                                        .bg(p.accent_dim)
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.accent)
                                        .child("◈ Canvas Cached"),
                                )
                            })
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(rgba(0xffffffaa))
                                    .child(format!("{title} — {artist}")),
                            ),
                    ),
            )
        })
        // Vertical glassy VolumePill (right edge, auto-hides with chrome)
        .when(chrome_visible, |root| {
            root.child(
                div()
                    .id("fs-volume-pill")
                    .absolute()
                    .right(px(28.0))
                    .top(px(220.0))
                    .w(px(36.0))
                    .h(px(150.0))
                    .py(px(10.0))
                    .rounded(px(999.0))
                    .bg(rgba(0x00000055))
                    .border_1()
                    .border_color(rgba(0xffffff22))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_between()
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                        let dy: f32 = ev.delta.pixel_delta(px(20.0)).y.into();
                        if dy.abs() > 0.1 {
                            this.adjust_volume_delta(if dy > 0.0 { 0.05 } else { -0.05 }, cx);
                        }
                    }))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(96.0))
                            .rounded_full()
                            .bg(rgba(0xffffff28))
                            .flex()
                            .flex_col()
                            .justify_end()
                            .overflow_hidden()
                            .child(
                                div()
                                    .w_full()
                                    .h(gpui::relative(vol_ratio))
                                    .rounded_full()
                                    .bg(p.accent),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgba(0xffffffbb))
                            .child(format!("{}", (app.snapshot.volume * 100.0).round() as u32)),
                    ),
            )
        })
        .child(center_stage)
        // Bottom Transport in Fullscreen (auto-hides after 3000ms idle)
        .when(chrome_visible, |root| {
            root.child(
                div()
                    .w_full()
                    .max_w(px(620.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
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
                                            .h(px(5.0))
                                            .rounded_full()
                                            .bg(rgba(0xffffff2c))
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(gpui::relative(progress))
                                                    .rounded_full()
                                                    .bg(p.accent),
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
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(24.0))
                            .child(
                                div()
                                    .id("fs-prev")
                                    .text_size(px(22.0))
                                    .text_color(rgb(0xffffff))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.play_previous(cx)))
                                    .child("⏮"),
                            )
                            .child(
                                div()
                                    .id("fs-play")
                                    .w(px(54.0))
                                    .h(px(54.0))
                                    .rounded_full()
                                    .bg(p.accent)
                                    .text_color(p.accent_fg)
                                    .text_size(px(20.0))
                                    .font_weight(FontWeight::BOLD)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle_play_pause(cx)))
                                    .child(if is_playing { "❚❚" } else { "▶" }),
                            )
                            .child(
                                div()
                                    .id("fs-next")
                                    .text_size(px(22.0))
                                    .text_color(rgb(0xffffff))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.play_next(true, cx)))
                                    .child("⏭"),
                            ),
                    ),
            )
        })
        .into_any_element()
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
        .px(px(13.0))
        .py(px(7.0))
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
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(10.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xffffff77))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_right()
                .text_size(px(11.5))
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
