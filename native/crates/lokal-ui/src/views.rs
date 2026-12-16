use crate::app::{FullscreenMode, InspectorTab, LokalApp, NavPage, TextInputTarget};
use crate::extra_pages;
use crate::pages;
use crate::theme::{
    ThemePalette, fullscreen_backdrop, inspector_backdrop, player_bar_backdrop, rgb_with_alpha,
};
use crate::widgets::{
    accent_color_for_index, artwork_box, bounds_tracker, pill_button, quality_badge, spectrum_bars,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ObjectFit,
    ParentElement, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px, rgb, rgba,
};
use lokal_core::lyrics::{LyricsProvider, active_line_index};
use lokal_core::model::{PlaybackStatus, RepeatMode, format_duration};
use lokal_core::playlists::SmartPlaylistKind;

pub fn render_root(app: &mut LokalApp, window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.theme.palette();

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
            pages::render_track_list_page(app, "Album".into(), String::new(), false, hero, window, cx)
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
            pages::render_track_list_page(app, "Artist".into(), String::new(), false, hero, window, cx)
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
            pages::render_track_list_page(app, "Genre".into(), String::new(), false, hero, window, cx)
        }
        NavPage::Radio => extra_pages::render_radio(app, window, cx),
        NavPage::AudioQuality => pages::render_quality_audit(app, window, cx),
        NavPage::EngineEq => pages::render_engine_eq(app, window, cx),
        NavPage::Settings => extra_pages::render_settings(app, window, cx),
    };

    let mut shell = div()
        .id("lokal-root")
        .track_focus(&app.focus_handle)
        .on_key_down(cx.listener(LokalApp::handle_key_down))
        .size_full()
        .relative()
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
                        .child(main_content),
                )
                .when(app.inspector_open, |d| d.child(render_inspector(app, p, cx))),
        )
        .child(render_player_bar(app, p, cx));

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
            "Type to filter library…|".to_string()
        } else {
            "Search tracks, albums, artists, genres…  (/ or Ctrl+K)".to_string()
        }
    } else if search_focused {
        format!("{}|", app.search_query)
    } else {
        app.search_query.clone()
    };

    div()
        .h(px(50.0))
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
        // Left: Brand + Settings Quick Button
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    img(app.logo_image.clone())
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(6.0))
                        .object_fit(ObjectFit::Cover),
                )
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child("LOKAL"),
                )
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(999.0))
                        .bg(p.accent_dim)
                        .text_size(px(9.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child("RUST v2"),
                )
                .child(
                    div()
                        .id("top-settings-btn")
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(14.0))
                        .text_color(if app.page == NavPage::Settings {
                            p.accent
                        } else {
                            p.muted
                        })
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface2).text_color(p.text))
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(NavPage::Settings, cx)))
                        .child("⚙"),
                ),
        )
        // Center: Home pill + Search Input + Shuffle
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("top-home-btn")
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded(px(999.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3))
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(NavPage::Home, cx)))
                        .child("⌂"),
                )
                .child(
                    div()
                        .id("top-search-box")
                        .w(px(400.0))
                        .h(px(34.0))
                        .px(px(14.0))
                        .rounded(px(999.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if search_focused { p.accent } else { p.border })
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .cursor_text()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.input_target = TextInputTarget::GlobalSearch;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.5))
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
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.search_query.clear();
                                            this.recompute_filtered_tracks();
                                            cx.notify();
                                        }),
                                    )
                                    .child("✕"),
                            )
                        }),
                )
                .child(
                    div()
                        .id("top-shuffle-btn")
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded(px(999.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .text_color(if app.queue.shuffle { p.accent } else { p.muted })
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3).text_color(p.text))
                        .on_click(cx.listener(|this, _, _, cx| this.shuffle_all(cx)))
                        .child("⇄"),
                ),
        )
        // Right: Telemetry Pill + Theme Switcher + Inspector Toggle
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("telemetry-chip")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(999.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(11.0))
                        .text_color(p.muted)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3).text_color(p.text))
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(NavPage::EngineEq, cx)))
                        .child(format!(
                            "⚡ {:.0} ms · {:.0} MiB",
                            app.telemetry.window_open_ms, app.telemetry.rss_mib
                        )),
                )
                .child(
                    div()
                        .id("theme-cycle-btn")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(999.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(11.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.theme = this.theme.next();
                            this.save_settings();
                            cx.notify();
                        }))
                        .child(format!("◐ {}", app.theme.name())),
                )
                .child(
                    div()
                        .id("toggle-inspector-top")
                        .w(px(30.0))
                        .h(px(30.0))
                        .rounded(px(8.0))
                        .bg(if app.inspector_open { p.accent_dim } else { p.surface2 })
                        .border_1()
                        .border_color(if app.inspector_open { p.accent } else { p.border })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(if app.inspector_open { p.accent } else { p.muted })
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.inspector_open = !this.inspector_open;
                            this.save_settings();
                            cx.notify();
                        }))
                        .child("◫"),
                ),
        )
        .into_any_element()
}

fn render_sidebar(app: &LokalApp, p: ThemePalette, cx: &mut Context<LokalApp>) -> AnyElement {
    let nav_items: [(&'static str, &'static str, NavPage); 10] = [
        ("⌂", "Home", NavPage::Home),
        ("♫", "Library", NavPage::Library),
        ("▮", "Recap", NavPage::Recap),
        ("◎", "Albums", NavPage::Albums),
        ("◉", "Artists", NavPage::Artists),
        ("◆", "Genres", NavPage::Genres),
        ("◌", "Radio", NavPage::Radio),
        ("◈", "Audio Quality", NavPage::AudioQuality),
        ("⚡", "Engine & EQ", NavPage::EngineEq),
        ("⚙", "Settings", NavPage::Settings),
    ];

    let mut nav_col = div().flex().flex_col().gap(px(2.0));
    for (idx, (icon, label, page)) in nav_items.into_iter().enumerate() {
        let active = app.page == page;
        let page_target = page.clone();
        nav_col = nav_col.child(
            div()
                .id(("nav-item", idx))
                .px(px(11.0))
                .py(px(6.5))
                .rounded(px(9.0))
                .bg(if active { p.accent_dim } else { rgba(0x00000000) })
                .text_color(if active { p.accent } else { p.muted })
                .hover(move |s| {
                    s.bg(if active { p.accent_dim } else { p.surface2 })
                        .text_color(if active { p.accent } else { p.text })
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(page_target.clone(), cx);
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(9.0))
                .child(div().w(px(15.0)).text_size(px(12.5)).child(icon))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                        .child(label),
                ),
        );
    }

    let mut pl_col = div()
        .id("sidebar-playlists-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(3.0));

    // Liked Songs
    let liked_active = app.page == NavPage::Liked;
    pl_col = pl_col.child(
        div()
            .id("nav-liked-songs")
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(if liked_active { p.accent_dim } else { rgba(0x00000000) })
            .hover(move |s| s.bg(if liked_active { p.accent_dim } else { p.surface2 }))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.navigate(NavPage::Liked, cx)))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded(px(5.0))
                    .bg(p.accent_dim)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(p.accent)
                    .child("♥"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if liked_active { p.accent } else { p.text })
                    .truncate()
                    .child(format!("Liked Songs ({})", app.library.stats.liked_count)),
            ),
    );

    // Smart Playlists
    for (sidx, kind) in SmartPlaylistKind::ALL.iter().enumerate() {
        let active = app.page == NavPage::SmartPlaylist(*kind);
        let k_copy = *kind;
        pl_col = pl_col.child(
            div()
                .id(("nav-smart-pl", sidx))
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(8.0))
                .bg(if active { p.accent_dim } else { rgba(0x00000000) })
                .hover(move |s| s.bg(if active { p.accent_dim } else { p.surface2 }))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(NavPage::SmartPlaylist(k_copy), cx);
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(5.0))
                        .bg(p.surface2)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.5))
                        .text_color(p.purple)
                        .child(kind.icon()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .text_color(if active { p.accent } else { p.muted })
                        .truncate()
                        .child(kind.title()),
                ),
        );
    }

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
                .child(preview),
        );
    }

    for (idx, pl) in app.playlists.iter().enumerate() {
        let active = app.page == NavPage::Playlist(pl.id.clone());
        let pl_id = pl.id.clone();
        let name = pl.name.clone();
        let tint = accent_color_for_index(idx + 1);
        pl_col = pl_col.child(
            div()
                .id(("nav-pl", idx))
                .px(px(10.0))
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
                .gap(px(8.0))
                .child(artwork_box(pl.cover_path.as_deref(), 22.0, 5.0, tint, p))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .text_color(if active { p.accent } else { p.muted })
                        .truncate()
                        .child(name),
                ),
        );
    }

    div()
        .w(px(222.0))
        .flex_shrink_0()
        .h_full()
        .bg(p.surface)
        .border_r_1()
        .border_color(p.border)
        .px(px(11.0))
        .pt(px(10.0))
        .pb(px(96.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(nav_col)
        .child(div().h(px(1.0)).w_full().bg(p.border))
        .child(
            div()
                .px(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted2)
                        .child("PLAYLISTS"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id("import-m3u-sidebar")
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.0))
                                .text_color(p.muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface2).text_color(p.accent))
                                .on_click(cx.listener(|this, _, _, cx| this.import_m3u_playlist(cx)))
                                .child("↓"),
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
                                .text_size(px(14.0))
                                .text_color(p.muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface2).text_color(p.accent))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.input_target = TextInputTarget::NewPlaylist;
                                    this.new_playlist_name.clear();
                                    cx.notify();
                                }))
                                .child("+"),
                        ),
                ),
        )
        .child(pl_col)
        .into_any_element()
}

fn render_inspector(app: &LokalApp, p: ThemePalette, cx: &mut Context<LokalApp>) -> AnyElement {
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
        InspectorTab::Lyrics => render_inspector_lyrics(app, p, cx),
        InspectorTab::Queue => render_inspector_queue(app, p, cx),
    };

    div()
        .w(px(308.0))
        .flex_shrink_0()
        .h_full()
        .border_l_1()
        .border_color(p.border)
        .bg(inspector_backdrop(app.current_dominant, p))
        .px(px(16.0))
        .pt(px(14.0))
        .pb(px(98.0))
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
                        .text_size(px(13.0))
                        .text_color(p.muted)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.inspector_open = false;
                            this.save_settings();
                            cx.notify();
                        }))
                        .child("›"),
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

    let Some(track) = app.current_track() else {
        return div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(div().text_size(px(13.0)).text_color(p.muted).child("Nothing playing yet"))
            .child(
                div()
                    .id("insp-demo-btn")
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(p.accent)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.accent_fg)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.generate_demo_track(cx)))
                    .child("▶ Play 24-bit Demo Track"),
            )
            .into_any_element();
    };

    let track_idx = app.current_track_index.unwrap_or(0);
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
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.editing_tags {
                                this.editing_tags = false;
                                this.input_target = TextInputTarget::None;
                                cx.notify();
                            } else {
                                this.begin_edit_tags(cx);
                            }
                        }))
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

    // Inline On-Disk Metadata Tag Editor (writes via lofty + updates lokal.db!)
    if app.editing_tags {
        details = details.child(
            div()
                .p(px(12.0))
                .rounded(px(12.0))
                .bg(rgba(0x00000066))
                .border_1()
                .border_color(p.accent)
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child("EDIT AUDIO TAGS (TAB TO CYCLE · ENTER TO SAVE)"),
                )
                .child(tag_input_row("Title", &app.tag_title, app.input_target == TextInputTarget::TagTitle, TextInputTarget::TagTitle, p, cx))
                .child(tag_input_row("Artist", &app.tag_artist, app.input_target == TextInputTarget::TagArtist, TextInputTarget::TagArtist, p, cx))
                .child(tag_input_row("Album", &app.tag_album, app.input_target == TextInputTarget::TagAlbum, TextInputTarget::TagAlbum, p, cx))
                .child(tag_input_row("Genre", &app.tag_genre, app.input_target == TextInputTarget::TagGenre, TextInputTarget::TagGenre, p, cx))
                .child(tag_input_row("Year", &app.tag_year, app.input_target == TextInputTarget::TagYear, TextInputTarget::TagYear, p, cx))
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
        .on_click(cx.listener(move |this, _, _, cx| {
            this.input_target = target;
            cx.notify();
        }))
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

    let Some(ref doc) = app.current_lyrics else {
        return div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(providers_bar)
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

    let active = active_line_index(doc, app.snapshot.position_secs);
    let mut col = div()
        .id("insp-lyrics-scroll")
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
                .font_weight(if is_active { FontWeight::BOLD } else { FontWeight::MEDIUM })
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
                        .child(format!("UP NEXT ({})", upcoming.len())),
                )
                .when(!upcoming.is_empty(), |d| {
                    d.child(
                        div()
                            .id("clear-queue-btn")
                            .text_size(px(11.0))
                            .text_color(p.muted)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.queue.clear();
                                cx.notify();
                            }))
                            .child("Clear"),
                    )
                }),
        );

    if upcoming.is_empty() {
        return col
            .child(
                div()
                    .pt(px(24.0))
                    .text_size(px(12.5))
                    .text_color(p.muted)
                    .child("Queue is empty. Play an album, mix, or click +Q on any track."),
            )
            .into_any_element();
    }

    for (offset, track_idx) in upcoming.into_iter().take(40).enumerate() {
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
                .gap(px(9.0))
                .child(artwork_box(art.as_deref(), 34.0, 6.0, tint, p))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.5))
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
                        .px(px(4.0))
                        .text_size(px(11.0))
                        .text_color(p.muted2)
                        .hover(move |s| s.text_color(p.red))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.queue.remove_upcoming(offset);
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
    let vol_ratio = if app.snapshot.muted {
        0.0
    } else {
        app.snapshot.volume.clamp(0.0, 1.0)
    };
    let speed = app.settings.playback_speed;

    let (title, artist, art, tier, liked, track_idx_opt) = if let Some(ref st) = app.active_station {
        (
            st.name.clone(),
            format!("● LIVE RADIO · {}", st.country),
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
            "Ready to Play".to_string(),
            "Lokal Native Rust Engine".to_string(),
            None,
            None,
            false,
            None,
        )
    };

    div()
        .absolute()
        .bottom(px(12.0))
        .left(px(14.0))
        .right(px(14.0))
        .h(px(78.0))
        .px(px(16.0))
        .rounded(px(18.0))
        .bg(player_bar_backdrop(app.current_dominant, p))
        .border_1()
        .border_color(rgba(0xffffff22))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        // Left: Now Playing Info
        .child(
            div()
                .w(px(280.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(11.0))
                .child(
                    div()
                        .id("bar-art-fs")
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.current_track().is_some() || this.active_station.is_some() {
                                this.fullscreen = FullscreenMode::Player;
                                cx.notify();
                            }
                        }))
                        .child(artwork_box(art.as_deref(), 50.0, 10.0, app.current_dominant, p)),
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
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(if is_live { p.accent } else { p.muted })
                                .truncate()
                                .child(artist),
                        )
                        .child(
                            div()
                                .pt(px(2.0))
                                .flex()
                                .flex_row()
                                .gap(px(5.0))
                                .when_some(tier, |d, q| d.child(quality_badge(q, p)))
                                .when((speed - 1.0).abs() > 0.02 && !is_live, |d| {
                                    d.child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(px(999.0))
                                            .bg(p.accent_dim)
                                            .text_size(px(9.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(p.accent)
                                            .child(format!("{speed}×")),
                                    )
                                }),
                        ),
                )
                .when_some(track_idx_opt, |d, tidx| {
                    d.child(
                        div()
                            .id("bar-like-btn")
                            .text_size(px(16.0))
                            .text_color(if liked { p.accent } else { p.muted })
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_like(tidx, cx)))
                            .child(if liked { "♥" } else { "♡" }),
                    )
                }),
        )
        // Center: Transport + Scrubbable Progress Bar
        .child(
            div()
                .flex_1()
                .max_w(px(520.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(18.0))
                        .child(
                            div()
                                .id("btn-shuffle")
                                .text_size(px(14.0))
                                .text_color(if app.queue.shuffle { p.accent } else { p.muted })
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.queue.toggle_shuffle();
                                    this.save_settings();
                                    cx.notify();
                                }))
                                .child("⇄"),
                        )
                        .child(
                            div()
                                .id("btn-prev")
                                .text_size(px(16.0))
                                .text_color(p.text)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.play_previous(cx)))
                                .child("⏮"),
                        )
                        .child(
                            div()
                                .id("btn-play-pause")
                                .w(px(38.0))
                                .h(px(38.0))
                                .rounded_full()
                                .bg(p.accent)
                                .text_color(p.accent_fg)
                                .text_size(px(15.0))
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
                                .id("btn-next")
                                .text_size(px(16.0))
                                .text_color(p.text)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.play_next(true, cx)))
                                .child("⏭"),
                        )
                        .child(
                            div()
                                .id("btn-repeat")
                                .text_size(px(13.5))
                                .text_color(if app.queue.repeat != RepeatMode::Off {
                                    p.accent
                                } else {
                                    p.muted
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.queue.cycle_repeat();
                                    this.save_settings();
                                    cx.notify();
                                }))
                                .child(match app.queue.repeat {
                                    RepeatMode::Off => "↻",
                                    RepeatMode::All => "↻",
                                    RepeatMode::One => "↻1",
                                }),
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
                                .w(px(38.0))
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
                                .h(px(16.0))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                        this.seek_from_click(false, ev.position.x, cx);
                                    }),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(4.5))
                                        .rounded_full()
                                        .bg(rgba(0xffffff26))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui::relative(progress))
                                                .rounded_full()
                                                .bg(p.accent),
                                        ),
                                )
                                .child(bounds_tracker(app.seek_bounds.clone())),
                        )
                        .child(
                            div()
                                .w(px(38.0))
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
        // Right: Live FFT Spectrum + Visualizer/Lyrics/Fullscreen + Volume Slider
        .child(
            div()
                .w(px(332.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(11.0))
                .child(
                    div()
                        .id("bar-viz-trigger")
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fullscreen = FullscreenMode::Visualizer;
                            cx.notify();
                        }))
                        .child(spectrum_bars(&app.snapshot.spectrum, p.accent, 2.5, 24.0, 1.5)),
                )
                .child(
                    div()
                        .id("bar-lyrics-btn")
                        .text_size(px(14.0))
                        .text_color(p.muted)
                        .hover(move |s| s.text_color(p.accent))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fullscreen = FullscreenMode::Lyrics;
                            cx.notify();
                        }))
                        .child("♪"),
                )
                .child(
                    div()
                        .id("bar-fs-btn")
                        .text_size(px(14.0))
                        .text_color(p.muted)
                        .hover(move |s| s.text_color(p.accent))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fullscreen = FullscreenMode::Player;
                            cx.notify();
                        }))
                        .child("⤢"),
                )
                .child(
                    div()
                        .id("bar-mute-btn")
                        .text_size(px(14.0))
                        .text_color(if app.snapshot.muted { p.red } else { p.text })
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.audio.toggle_mute();
                            this.snapshot = this.audio.snapshot();
                            cx.notify();
                        }))
                        .child(if app.snapshot.muted || vol_ratio < 0.01 {
                            "🔇"
                        } else {
                            "🔊"
                        }),
                )
                .child(
                    div()
                        .id("player-vol-bar")
                        .relative()
                        .w(px(86.0))
                        .h(px(16.0))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                this.volume_from_click(false, ev.position.x, cx);
                            }),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(4.5))
                                .rounded_full()
                                .bg(rgba(0xffffff28))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(vol_ratio))
                                        .rounded_full()
                                        .bg(p.accent),
                                ),
                        )
                        .child(bounds_tracker(app.vol_bounds.clone())),
                ),
        )
        .into_any_element()
}

fn render_fullscreen(
    app: &mut LokalApp,
    _window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let p = app.theme.palette();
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
        FullscreenMode::Visualizer => div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(32.0))
            .child(spectrum_bars(&app.snapshot.spectrum, p.accent, 22.0, 320.0, 8.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(28.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffffff))
                            .child(title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(15.0))
                            .text_color(rgba(0xffffffbb))
                            .child(artist.clone()),
                    ),
            )
            .into_any_element(),
        FullscreenMode::Lyrics => {
            if let Some(ref doc) = app.current_lyrics {
                let active = active_line_index(doc, app.snapshot.position_secs);
                let mut lyr = div()
                    .id("fs-lyrics-scroll")
                    .flex_1()
                    .w_full()
                    .max_w(px(860.0))
                    .overflow_y_scroll()
                    .py(px(28.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0));

                for (idx, line) in doc.lines.iter().enumerate() {
                    let is_act = active == Some(idx);
                    let is_past = active.map(|a| idx < a).unwrap_or(false);
                    let seek_t = line.time_secs;

                    if is_act && !line.words.is_empty() {
                        let mut word_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                        for w in &line.words {
                            let lit = app.snapshot.position_secs + 0.05 >= w.start_secs;
                            word_row = word_row.child(
                                div()
                                    .text_size(px(34.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if lit { p.accent } else { rgba(0xffffff88) })
                                    .child(w.text.clone()),
                            );
                        }
                        lyr = lyr.child(
                            div()
                                .id(("fs-lyr", idx))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(t) = seek_t {
                                        this.audio.seek(t);
                                        cx.notify();
                                    }
                                }))
                                .child(word_row),
                        );
                    } else {
                        lyr = lyr.child(
                            div()
                                .id(("fs-lyr", idx))
                                .text_size(if is_act { px(34.0) } else { px(26.0) })
                                .font_weight(if is_act {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::SEMIBOLD
                                })
                                .text_color(if is_act {
                                    rgb(0xffffff)
                                } else if is_past {
                                    rgba(0xffffff44)
                                } else {
                                    rgba(0xffffff74)
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(t) = seek_t {
                                        this.audio.seek(t);
                                        cx.notify();
                                    }
                                }))
                                .child(line.text.clone()),
                        );
                    }
                }
                lyr.into_any_element()
            } else {
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .text_size(px(22.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(0xffffffaa))
                            .child("No synced lyrics loaded for this song"),
                    )
                    .child(
                        div()
                            .id("fs-fetch-lrclib")
                            .px(px(18.0))
                            .py(px(10.0))
                            .rounded(px(999.0))
                            .bg(p.accent)
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.accent_fg)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request_online_lyrics(LyricsProvider::Auto, cx);
                            }))
                            .child("Fetch Online Synced Lyrics"),
                    )
                    .into_any_element()
            }
        }
        FullscreenMode::Player | FullscreenMode::None => div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(22.0))
            .child(artwork_box(art.as_deref(), 360.0, 22.0, app.current_dominant, p))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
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
            .child(spectrum_bars(&app.snapshot.spectrum, p.accent, 6.0, 44.0, 3.0))
            .into_any_element(),
    };

    div()
        .id("lokal-fullscreen")
        .track_focus(&app.focus_handle)
        .on_key_down(cx.listener(LokalApp::handle_key_down))
        .size_full()
        .bg(fullscreen_backdrop(app.current_dominant))
        .px(px(36.0))
        .py(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        // Top Bar
        .child(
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
                        .child(fs_mode_pill("◎ Player", mode == FullscreenMode::Player, FullscreenMode::Player, p, cx))
                        .child(fs_mode_pill("♪ Lyrics", mode == FullscreenMode::Lyrics, FullscreenMode::Lyrics, p, cx))
                        .child(fs_mode_pill("◈ Visualizer", mode == FullscreenMode::Visualizer, FullscreenMode::Visualizer, p, cx)),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgba(0xffffffaa))
                        .child(format!("{title} — {artist}")),
                ),
        )
        .child(center_stage)
        // Bottom Transport in Fullscreen
        .child(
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
                                    cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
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
