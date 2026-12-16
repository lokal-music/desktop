use crate::app::{LokalApp, NavPage, SettingsTab, TextInputTarget};
use crate::theme::{ThemeKind, ThemePalette, mix_card_gradient};
use crate::widgets::{accent_color_for_index, artwork_box, pill_button};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, rgb, rgba,
};
use lokal_core::model::format_duration;
use lokal_core::radio::RADIO_GENRES;
use lokal_core::recap::RecapPeriod;

pub fn render_recap(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.theme.palette();
    let rep = app.recap_report.clone();

    let mut period_bar = div().flex().flex_row().gap(px(6.0));
    for period in RecapPeriod::ALL {
        let active = app.recap_period == period;
        period_bar = period_bar.child(
            pill_button(period.label(), active, p)
                .id(("recap-period", period as usize))
                .on_click(cx.listener(move |this, _, _, cx| this.set_recap_period(period, cx))),
        );
    }

    let peak_label = rep
        .peak_hour
        .map(|h| format!("{h:02}:00"))
        .unwrap_or_else(|| "—".into());

    // 24-Hour Listening Activity Histogram
    let max_hour_plays = rep.hourly_plays.iter().copied().max().unwrap_or(1).max(1);
    let mut hour_bars = div()
        .h(px(110.0))
        .flex()
        .flex_row()
        .items_end()
        .gap(px(4.0))
        .pt(px(8.0));
    for (h, &plays) in rep.hourly_plays.iter().enumerate() {
        let pct = plays as f32 / max_hour_plays as f32;
        let bar_h = (pct * 86.0).max(3.0);
        let is_peak = rep.peak_hour == Some(h);
        hour_bars = hour_bars.child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .gap(px(4.0))
                .child(
                    div()
                        .w_full()
                        .h(px(bar_h))
                        .rounded(px(4.0))
                        .bg(if is_peak {
                            p.accent
                        } else if plays > 0 {
                            p.purple
                        } else {
                            p.surface3
                        }),
                )
                .child(
                    div()
                        .text_size(px(9.0))
                        .text_color(p.muted2)
                        .child(if h % 3 == 0 {
                            format!("{h:02}")
                        } else {
                            String::new()
                        }),
                ),
        );
    }

    // Top Artists with horizontal bars
    let max_artist = rep
        .top_artists
        .first()
        .map(|a| a.plays)
        .unwrap_or(1)
        .max(1);
    let mut artists_col = div().flex().flex_col().gap(px(10.0));
    for (idx, a) in rep.top_artists.iter().enumerate() {
        let ratio = (a.plays as f32 / max_artist as f32).clamp(0.08, 1.0);
        let tint = accent_color_for_index(idx);
        artists_col = artists_col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(22.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if idx == 0 { p.accent } else { p.muted })
                        .child(format!("#{}", idx + 1)),
                )
                .child(artwork_box(a.artwork_path.as_deref(), 36.0, 999.0, tint, p))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.text)
                                        .truncate()
                                        .child(a.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(p.muted)
                                        .child(format!("{} plays · {:.0}m", a.plays, a.minutes)),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(5.0))
                                .rounded_full()
                                .bg(p.surface3)
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(ratio))
                                        .rounded_full()
                                        .bg(if idx == 0 { p.accent } else { p.purple }),
                                ),
                        ),
                ),
        );
    }

    // Top Tracks (clickable to play!)
    let mut tracks_col = div().flex().flex_col().gap(px(6.0));
    for (idx, t) in rep.top_tracks.iter().enumerate() {
        let tint = accent_color_for_index(idx + 1);
        let play_idx = t.track_index;
        tracks_col = tracks_col.child(
            div()
                .id(("recap-track", idx))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(10.0))
                .bg(p.surface2)
                .hover(move |s| s.bg(p.surface3))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(ti) = play_idx {
                        this.play_list(vec![ti], 0, cx);
                    }
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(22.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if idx == 0 { p.accent } else { p.muted })
                        .child(format!("{}", idx + 1)),
                )
                .child(artwork_box(t.artwork_path.as_deref(), 36.0, 6.0, tint, p))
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
                                .child(t.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.muted)
                                .truncate()
                                .child(t.subtitle.clone()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.accent)
                        .child(format!("{} plays", t.plays)),
                ),
        );
    }

    // Top Genres pills
    let mut genres_row = div().flex().flex_row().flex_wrap().gap(px(8.0));
    for g in &rep.top_genres {
        genres_row = genres_row.child(
            div()
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(999.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.border)
                .text_size(px(12.0))
                .text_color(p.text)
                .child(format!("{} · {} plays", g.name, g.plays)),
        );
    }

    div()
        .id("recap-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(28.0))
        .py(px(24.0))
        .pb(px(116.0))
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_end()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("Listening Recap"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child("Computed natively from your shared lokal.db play_history"),
                        ),
                )
                .child(period_bar),
        )
        // KPI row
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(12.0))
                .child(recap_stat("LISTENING TIME", format!("{:.0} min", rep.total_minutes), format!("{:.1} hours", rep.total_minutes / 60.0), p.accent, p))
                .child(recap_stat("TOTAL PLAYS", format!("{}", rep.total_plays), format!("{} unique tracks", rep.unique_tracks), p.purple, p))
                .child(recap_stat("ARTISTS HEARD", format!("{}", rep.unique_artists), "Across selected period".into(), p.green, p))
                .child(recap_stat("PEAK HOUR", peak_label, "Most active listening hour".into(), p.blue, p)),
        )
        .when(rep.total_plays == 0, |d| {
            d.child(
                div()
                    .p(px(28.0))
                    .rounded(px(16.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(13.5))
                    .text_color(p.muted)
                    .child("No plays recorded in this period yet — start playing tracks (or switch to All Time) to populate your Recap!"),
            )
        })
        .when(rep.total_plays > 0, |d| {
            d.child(
                div()
                    .p(px(18.0))
                    .rounded(px(16.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.muted)
                            .child("LISTENING CLOCK (24H LOCAL TIME)"),
                    )
                    .child(hour_bars),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex_1()
                            .p(px(18.0))
                            .rounded(px(16.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.muted)
                                    .child("TOP ARTISTS"),
                            )
                            .child(artists_col),
                    )
                    .child(
                        div()
                            .flex_1()
                            .p(px(18.0))
                            .rounded(px(16.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.muted)
                                    .child("TOP TRACKS (CLICK TO PLAY)"),
                            )
                            .child(tracks_col),
                    ),
            )
            .when(!rep.top_genres.is_empty(), |d2| {
                d2.child(
                    div()
                        .p(px(18.0))
                        .rounded(px(16.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.muted)
                                .child("TOP GENRES"),
                        )
                        .child(genres_row),
                )
            })
        })
        .into_any_element()
}

pub fn render_genres(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.theme.palette();
    let q = app.search_query.to_ascii_lowercase();
    let mut grid = div().flex().flex_row().flex_wrap().gap(px(14.0));

    for (idx, g) in app.library.genres.iter().enumerate() {
        if !q.is_empty() && !g.name.to_ascii_lowercase().contains(&q) {
            continue;
        }
        let tint = accent_color_for_index(idx);
        let name = g.name.clone();
        let meta = format!(
            "{} tracks · {}",
            g.track_indices.len(),
            format_duration(g.total_duration_secs)
        );
        grid = grid.child(
            div()
                .id(("genre-card", idx))
                .w(px(216.0))
                .h(px(108.0))
                .p(px(16.0))
                .rounded(px(16.0))
                .bg(mix_card_gradient(tint))
                .border_1()
                .border_color(rgba(0xffffff24))
                .cursor_pointer()
                .hover(|s| s.border_color(rgba(0xffffff66)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(NavPage::GenreDetail(idx), cx);
                }))
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .truncate()
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgba(0xffffffcc))
                        .child(meta),
                ),
        );
    }

    div()
        .id("genres-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(28.0))
        .py(px(24.0))
        .pb(px(116.0))
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(
            div()
                .text_size(px(26.0))
                .font_weight(FontWeight::BOLD)
                .text_color(p.text)
                .child(format!("Genres ({})", app.library.genres.len())),
        )
        .when(app.library.genres.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(13.5))
                    .text_color(p.muted)
                    .child("No genre tags found in your library yet."),
            )
        })
        .child(grid)
        .into_any_element()
}

pub fn render_radio(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.theme.palette();
    let search_active = app.input_target == TextInputTarget::RadioSearch;
    let search_display = if app.radio_search.is_empty() {
        if search_active {
            "Type station name + Enter…|".into()
        } else {
            "Search live radio stations worldwide…".into()
        }
    } else if search_active {
        format!("{}|", app.radio_search)
    } else {
        app.radio_search.clone()
    };

    let mut genre_pills = div().flex().flex_row().flex_wrap().gap(px(6.0));
    genre_pills = genre_pills.child(
        pill_button(
            format!("★ Favorites ({})", app.settings.favorite_stations.len()),
            app.radio_show_favorites,
            p,
        )
        .id("radio-favs-pill")
        .on_click(cx.listener(|this, _, _, cx| {
            this.radio_show_favorites = true;
            cx.notify();
        })),
    );
    for (idx, &g) in RADIO_GENRES.iter().enumerate() {
        let active = !app.radio_show_favorites && app.radio_genre == g;
        let g_str = g.to_string();
        genre_pills = genre_pills.child(
            pill_button(g, active, p)
                .id(("radio-genre", idx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.radio_show_favorites = false;
                    this.radio_genre = g_str.clone();
                    this.radio_search.clear();
                    this.load_radio_stations(cx);
                })),
        );
    }

    let stations = if app.radio_show_favorites {
        app.settings.favorite_stations.clone()
    } else {
        app.radio_stations.clone()
    };

    let mut list = div().flex().flex_row().flex_wrap().gap(px(12.0));
    for (idx, st) in stations.iter().enumerate() {
        let is_playing_this = app
            .active_station
            .as_ref()
            .map(|a| a.id == st.id)
            .unwrap_or(false);
        let is_fav = app.settings.favorite_stations.iter().any(|f| f.id == st.id);
        let st_play = st.clone();
        let st_fav = st.clone();

        list = list.child(
            div()
                .id(("radio-card", idx))
                .w(px(286.0))
                .p(px(14.0))
                .rounded(px(14.0))
                .bg(if is_playing_this { p.accent_dim } else { p.surface })
                .border_1()
                .border_color(if is_playing_this { p.accent } else { p.border })
                .hover(move |s| s.bg(if is_playing_this { p.accent_dim } else { p.surface2 }))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.play_radio_station(st_play.clone(), cx);
                }))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_playing_this { p.accent } else { p.text })
                                .truncate()
                                .child(st.name.clone()),
                        )
                        .child(
                            div()
                                .id(("radio-fav-btn", idx))
                                .text_size(px(15.0))
                                .text_color(if is_fav { p.accent } else { p.muted2 })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.toggle_favorite_station(st_fav.clone(), cx);
                                    }),
                                )
                                .child(if is_fav { "★" } else { "☆" }),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(p.muted)
                        .truncate()
                        .child(if st.tags.is_empty() {
                            st.country.clone()
                        } else {
                            format!("{} · {}", st.country, st.tags)
                        }),
                )
                .child(
                    div()
                        .pt(px(2.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(999.0))
                                .bg(p.surface2)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.blue)
                                .child(if st.bitrate > 0 {
                                    format!("{} · {} kbps", st.codec, st.bitrate)
                                } else {
                                    st.codec.clone()
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if is_playing_this { p.accent } else { p.muted })
                                .child(if is_playing_this { "● ON AIR" } else { "▶ Stream" }),
                        ),
                ),
        );
    }

    div()
        .id("radio-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(28.0))
        .py(px(24.0))
        .pb(px(116.0))
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_end()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(26.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("Internet Radio"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child("Live streams decoded natively via Symphonia + EQ + FFT"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("radio-search-box")
                                .w(px(280.0))
                                .h(px(34.0))
                                .px(px(12.0))
                                .rounded(px(999.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(if search_active { p.accent } else { p.border })
                                .flex()
                                .items_center()
                                .cursor_text()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.input_target = TextInputTarget::RadioSearch;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(if app.radio_search.is_empty() {
                                            p.muted
                                        } else {
                                            p.text
                                        })
                                        .truncate()
                                        .child(search_display),
                                ),
                        )
                        .child(
                            div()
                                .id("radio-refresh-btn")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(999.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.radio_show_favorites = false;
                                    this.load_radio_stations(cx);
                                }))
                                .child(if app.radio_loading { "Loading…" } else { "Search" }),
                        ),
                ),
        )
        .child(genre_pills)
        .when(app.radio_loading, |d| {
            d.child(
                div()
                    .py(px(24.0))
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child("Fetching live stations from Radio Browser…"),
            )
        })
        .when(!app.radio_loading, |d| d.child(list))
        .into_any_element()
}

pub fn render_settings(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.theme.palette();
    let tabs: [(&'static str, SettingsTab); 6] = [
        ("Appearance", SettingsTab::Appearance),
        ("Library", SettingsTab::Library),
        ("Playback", SettingsTab::Playback),
        ("Addons", SettingsTab::Addons),
        ("Integrations", SettingsTab::Integrations),
        ("Shortcuts", SettingsTab::Shortcuts),
    ];

    let mut tab_row = div().flex().flex_row().gap(px(6.0));
    for (idx, (label, tab)) in tabs.into_iter().enumerate() {
        let active = app.settings_tab == tab;
        tab_row = tab_row.child(
            pill_button(label, active, p)
                .id(("set-tab", idx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings_tab = tab;
                    cx.notify();
                })),
        );
    }

    let body: AnyElement = match app.settings_tab {
        SettingsTab::Appearance => {
            let mut theme_cards = div().flex().flex_row().flex_wrap().gap(px(12.0));
            for (idx, tk) in ThemeKind::ALL.iter().enumerate() {
                let active = app.theme == *tk;
                let tp = tk.palette();
                let tk_copy = *tk;
                theme_cards = theme_cards.child(
                    div()
                        .id(("theme-card", idx))
                        .w(px(172.0))
                        .p(px(14.0))
                        .rounded(px(14.0))
                        .bg(tp.bg)
                        .border_1()
                        .border_color(if active { tp.accent } else { tp.border })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.theme = tk_copy;
                            this.save_settings();
                            cx.notify();
                        }))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(6.0))
                                .child(div().w(px(18.0)).h(px(18.0)).rounded_full().bg(tp.accent))
                                .child(div().w(px(18.0)).h(px(18.0)).rounded_full().bg(tp.surface2))
                                .child(div().w(px(18.0)).h(px(18.0)).rounded_full().bg(tp.purple)),
                        )
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(tp.text)
                                .child(tk.name()),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(if active { tp.accent } else { tp.muted })
                                .child(if active { "● Active" } else { "Select" }),
                        ),
                );
            }
            settings_card("THEME PALETTE", "All 5 Lokal themes apply instantaneously at native GPU frame rate.", theme_cards.into_any_element(), p)
        }
        SettingsTab::Library => {
            let mut folders_col = div().flex().flex_col().gap(px(8.0));
            for (idx, f) in app.music_folders.iter().enumerate() {
                folders_col = folders_col.child(
                    div()
                        .px(px(12.0))
                        .py(px(9.0))
                        .rounded(px(10.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.text)
                                .child(f.to_string_lossy().into_owned()),
                        )
                        .child(
                            div()
                                .id(("rm-folder", idx))
                                .text_size(px(11.5))
                                .text_color(p.red)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_music_folder(idx, cx);
                                }))
                                .child("Remove"),
                        ),
                );
            }
            let watcher_on = app.settings.watch_folders;
            let actions = div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(folders_col)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("set-add-folder")
                                .px(px(14.0))
                                .py(px(8.0))
                                .rounded(px(9.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.pick_and_scan_folder(cx)))
                                .child("+ Add Music Folder"),
                        )
                        .child(
                            div()
                                .id("set-rescan")
                                .px(px(14.0))
                                .py(px(8.0))
                                .rounded(px(9.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(p.border)
                                .text_size(px(12.0))
                                .text_color(p.text)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.start_background_scan(cx)))
                                .child("↻ Rescan All"),
                        )
                        .child(
                            div()
                                .id("set-toggle-watch")
                                .px(px(14.0))
                                .py(px(8.0))
                                .rounded(px(9.0))
                                .bg(if watcher_on { p.accent_dim } else { p.surface2 })
                                .border_1()
                                .border_color(if watcher_on { p.accent } else { p.border })
                                .text_size(px(12.0))
                                .text_color(if watcher_on { p.accent } else { p.muted })
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.watch_folders = !this.settings.watch_folders;
                                    if this.settings.watch_folders {
                                        this.watcher.watch_folders(&this.music_folders);
                                    } else {
                                        this.watcher.watch_folders(&[]);
                                    }
                                    this.save_settings();
                                    cx.notify();
                                }))
                                .child(if watcher_on {
                                    "● Live Folder Watcher: ON"
                                } else {
                                    "○ Live Folder Watcher: OFF"
                                }),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(p.muted)
                        .child(format!("Active SQLite DB: {}", app.telemetry.db_path_display)),
                );
            settings_card("MUSIC FOLDERS & LIVE WATCHER", "Drop new audio files into watched folders for automatic background indexing.", actions.into_any_element(), p)
        }
        SettingsTab::Playback => {
            let speeds: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
            let mut speed_row = div().flex().flex_row().gap(px(6.0));
            for (idx, &sp) in speeds.iter().enumerate() {
                let active = (app.settings.playback_speed - sp).abs() < 0.02;
                speed_row = speed_row.child(
                    pill_button(format!("{sp}×"), active, p)
                        .id(("set-speed", idx))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_playback_speed(sp, cx))),
                );
            }
            let fades: [f32; 5] = [0.0, 2.0, 4.0, 6.0, 8.0];
            let mut fade_row = div().flex().flex_row().gap(px(6.0));
            for (idx, &fd) in fades.iter().enumerate() {
                let active = (app.settings.crossfade_secs - fd).abs() < 0.1;
                let lbl = if fd < 0.1 { "Off".into() } else { format!("{}s", fd as u32) };
                fade_row = fade_row.child(
                    pill_button(lbl, active, p)
                        .id(("set-fade", idx))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_crossfade_secs(fd, cx))),
                );
            }
            let auto_lyr = app.settings.auto_fetch_lyrics;
            let content = div()
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Playback Speed"))
                        .child(speed_row),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Track Fade / Transition Envelope"))
                        .child(fade_row),
                )
                .child(
                    div()
                        .id("set-auto-lyrics")
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded(px(9.0))
                        .bg(if auto_lyr { p.accent_dim } else { p.surface2 })
                        .border_1()
                        .border_color(if auto_lyr { p.accent } else { p.border })
                        .text_size(px(12.0))
                        .text_color(if auto_lyr { p.accent } else { p.muted })
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.auto_fetch_lyrics = !this.settings.auto_fetch_lyrics;
                            this.save_settings();
                            cx.notify();
                        }))
                        .child(if auto_lyr {
                            "● Auto-fetch Online Synced Lyrics (BetterLyrics / LyricsPlus / LRCLIB): ON"
                        } else {
                            "○ Auto-fetch Online Synced Lyrics: OFF (Local & Manual only)"
                        }),
                );
            settings_card("PLAYBACK & LYRICS", "All playback preferences persist automatically in lokal.db.", content.into_any_element(), p)
        }
        SettingsTab::Addons => {
            let input_focused = app.input_target == TextInputTarget::AddonManifestUrl;
            let input_text = if app.addon_manifest_input.is_empty() {
                if input_focused {
                    "Paste https://.../manifest.json (Ctrl+V) + Enter|".into()
                } else {
                    "Paste Eclipse Music / Lokal addon manifest URL…".into()
                }
            } else if input_focused {
                format!("{}|", app.addon_manifest_input)
            } else {
                app.addon_manifest_input.clone()
            };

            let mut installed_col = div().flex().flex_col().gap(px(8.0));
            if app.settings.installed_addons.is_empty() {
                installed_col = installed_col.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .child("No addons installed. Lokal ships no third-party addons by default."),
                );
            } else {
                for (idx, a) in app.settings.installed_addons.iter().enumerate() {
                    installed_col = installed_col.child(
                        div()
                            .id(("addon-row", idx))
                            .px(px(12.0))
                            .py(px(9.0))
                            .rounded(px(10.0))
                            .bg(p.surface2)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child(format!("{} (v{})", a.name, a.version)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(p.muted)
                                            .child(a.base_url.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .id(("rm-addon", idx))
                                    .text_size(px(11.5))
                                    .text_color(p.red)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_addon(idx, cx);
                                    }))
                                    .child("Remove"),
                            ),
                    );
                }
            }

            let content = div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("addon-url-input")
                                .flex_1()
                                .h(px(36.0))
                                .px(px(12.0))
                                .rounded(px(9.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(if input_focused { p.accent } else { p.border })
                                .flex()
                                .items_center()
                                .cursor_text()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.input_target = TextInputTarget::AddonManifestUrl;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(if app.addon_manifest_input.is_empty() {
                                            p.muted
                                        } else {
                                            p.text
                                        })
                                        .truncate()
                                        .child(input_text),
                                ),
                        )
                        .child(
                            div()
                                .id("install-addon-btn")
                                .px(px(16.0))
                                .h(px(36.0))
                                .rounded(px(9.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.install_addon_from_input(cx);
                                }))
                                .child("Install Addon"),
                        ),
                )
                .child(installed_col);

            settings_card(
                "ECLIPSE / LOKAL PROTOCOL ADDONS",
                "Add compatible online source manifests (/manifest.json, /search, /stream) to search and stream from the Online page.",
                content.into_any_element(),
                p,
            )
        }
        SettingsTab::Integrations => {
            let lb_on = app.settings.listenbrainz_enabled;
            let discord_on = app.settings.discord_rpc_enabled;
            let discord_connected = app.discord_rpc.is_connected();
            let editing_tok = app.input_target == TextInputTarget::ListenBrainzToken;
            let tok_display = if app.settings.listenbrainz_token.is_empty() {
                if editing_tok {
                    "Paste ListenBrainz token (Ctrl+V) + Enter|".into()
                } else {
                    "Click to enter ListenBrainz User Token (opt-in)".into()
                }
            } else if editing_tok {
                format!("{}|", app.settings.listenbrainz_token)
            } else {
                let len = app.settings.listenbrainz_token.len();
                format!("Token saved ({len} chars) — click to edit")
            };

            let content = div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("discord-rpc-toggle")
                                .px(px(14.0))
                                .py(px(8.0))
                                .rounded(px(9.0))
                                .bg(if discord_on { p.accent } else { p.surface2 })
                                .border_1()
                                .border_color(if discord_on { p.accent } else { p.border })
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if discord_on { p.accent_fg } else { p.text })
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.discord_rpc_enabled = !this.settings.discord_rpc_enabled;
                                    this.save_settings();
                                    this.sync_discord();
                                    cx.notify();
                                }))
                                .child(if discord_on {
                                    "Discord Rich Presence: ON"
                                } else {
                                    "Discord Rich Presence: OFF"
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(if discord_connected { p.green } else { p.muted })
                                .child(if !discord_on {
                                    "Pure-Rust local Discord IPC (opt-in)"
                                } else if discord_connected {
                                    "● Connected to Discord IPC"
                                } else {
                                    "Waiting for Discord desktop client…"
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("lb-toggle-btn")
                                .px(px(14.0))
                                .py(px(8.0))
                                .rounded(px(9.0))
                                .bg(if lb_on { p.accent } else { p.surface2 })
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if lb_on { p.accent_fg } else { p.text })
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.listenbrainz_enabled = !this.settings.listenbrainz_enabled;
                                    this.save_settings();
                                    cx.notify();
                                }))
                                .child(if lb_on { "ListenBrainz: ON" } else { "ListenBrainz: OFF" }),
                        )
                        .child(
                            div()
                                .id("lb-token-box")
                                .flex_1()
                                .h(px(36.0))
                                .px(px(12.0))
                                .rounded(px(9.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(if editing_tok { p.accent } else { p.border })
                                .flex()
                                .items_center()
                                .cursor_text()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.input_target = TextInputTarget::ListenBrainzToken;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(if app.settings.listenbrainz_token.is_empty() {
                                            p.muted
                                        } else {
                                            p.text
                                        })
                                        .truncate()
                                        .child(tok_display),
                                ),
                        ),
                )
                .child(
                    div()
                        .pt(px(6.0))
                        .flex()
                        .flex_row()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("set-import-m3u")
                                .px(px(14.0))
                                .py(px(8.0))
                                .rounded(px(9.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(p.border)
                                .text_size(px(12.0))
                                .text_color(p.text)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface3))
                                .on_click(cx.listener(|this, _, _, cx| this.import_m3u_playlist(cx)))
                                .child("↓ Import M3U / M3U8 Playlist"),
                        ),
                );
            settings_card("OPT-IN INTEGRATIONS & PLAYLIST IMPORT", "Online scrobbling and Discord Rich Presence are strictly opt-in and never transmit data unless enabled.", content.into_any_element(), p)
        }
        SettingsTab::Shortcuts => {
            let rows = [
                ("Space", "Play / Pause"),
                ("/ or Ctrl+K", "Focus Search"),
                ("Left / Right", "Seek −5s / +5s"),
                ("Shift + Left / Right", "Previous / Next Track"),
                ("Up / Down", "Volume ±5%"),
                ("M", "Mute / Unmute"),
                ("F", "Fullscreen Player"),
                ("L", "Fullscreen Word-Synced Lyrics"),
                ("V", "Fullscreen Live FFT Visualizer"),
                ("I", "Toggle Right Inspector Panel"),
                ("S / R", "Toggle Shuffle / Cycle Repeat"),
                ("Esc", "Close Fullscreen / Cancel Edit"),
            ];
            let mut col = div().flex().flex_col().gap(px(6.0));
            for (k, desc) in rows {
                col = col.child(
                    div()
                        .py(px(6.0))
                        .border_b_1()
                        .border_color(p.border)
                        .flex()
                        .flex_row()
                        .justify_between()
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(p.border)
                                .text_size(px(11.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent)
                                .child(k),
                        )
                        .child(div().text_size(px(12.5)).text_color(p.text).child(desc)),
                );
            }
            settings_card("KEYBOARD SHORTCUTS", "Works everywhere when not typing in a text field.", col.into_any_element(), p)
        }
    };

    div()
        .id("settings-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(28.0))
        .py(px(24.0))
        .pb(px(116.0))
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(
            div()
                .text_size(px(26.0))
                .font_weight(FontWeight::BOLD)
                .text_color(p.text)
                .child("Settings"),
        )
        .child(tab_row)
        .child(body)
        .into_any_element()
}

fn recap_stat(
    label: &'static str,
    value: String,
    sub: String,
    accent: gpui::Rgba,
    p: ThemePalette,
) -> AnyElement {
    div()
        .flex_1()
        .p(px(16.0))
        .rounded(px(14.0))
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(FontWeight::BOLD)
                .text_color(p.muted2)
                .child(label),
        )
        .child(
            div()
                .text_size(px(24.0))
                .font_weight(FontWeight::BOLD)
                .text_color(accent)
                .child(value),
        )
        .child(div().text_size(px(11.5)).text_color(p.muted).child(sub))
        .into_any_element()
}

fn settings_card(
    title: &'static str,
    subtitle: &'static str,
    body: AnyElement,
    p: ThemePalette,
) -> AnyElement {
    div()
        .p(px(20.0))
        .rounded(px(16.0))
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child(title),
                )
                .child(div().text_size(px(12.0)).text_color(p.muted).child(subtitle)),
        )
        .child(body)
        .into_any_element()
}
