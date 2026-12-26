use crate::app::{LokalApp, NavPage, TextInputTarget};
use crate::theme::{ThemePalette, genre_card_gradient};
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
    let p = app.palette();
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
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            pill_button(
                                if app.show_recap_story { "◉ Story Card" } else { "Story Card" },
                                app.show_recap_story,
                                p,
                            )
                            .id("recap-story-toggle")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_recap_story = !this.show_recap_story;
                                cx.notify();
                            })),
                        )
                        .child(
                            pill_button("↗ Share Card", false, p)
                                .id("recap-share-btn")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.export_recap_share_card(cx);
                                })),
                        )
                        .child(period_bar),
                ),
        )
        .when(app.show_recap_story && rep.total_plays > 0, |d| {
            let top_a = rep.top_artists.first().map(|a| a.name.clone()).unwrap_or_else(|| "—".into());
            let top_t = rep.top_tracks.first().map(|t| t.name.clone()).unwrap_or_else(|| "—".into());
            let top_g = rep.top_genres.first().map(|g| g.name.clone()).unwrap_or_else(|| "—".into());
            d.child(
                div()
                    .p(px(28.0))
                    .rounded(px(20.0))
                    .bg(crate::theme::mix_card_gradient(app.current_dominant))
                    .border_1()
                    .border_color(rgba(0xffffff28))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(0xffffffaa))
                            .child(format!("LOKAL RECAP STORY · {}", app.recap_period.label().to_uppercase())),
                    )
                    .child(
                        div()
                            .font_family(crate::theme::FONT_DISPLAY)
                            .text_size(px(36.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffffff))
                            .child(format!("{:.0} minutes of pure listening", rep.total_minutes)),
                    )
                    .child(
                        div()
                            .text_size(px(14.5))
                            .text_color(rgba(0xffffffdd))
                            .child(format!("Top Artist: {top_a}  ·  Top Track: {top_t}  ·  Top Genre: {top_g}")),
                    ),
            )
        })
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
    let p = app.palette();
    let q = app.search_query.trim().to_ascii_lowercase();

    // Group genres into parent families matching Electron's `genreTaxonomy.json`.
    let mut grouped: std::collections::BTreeMap<String, Vec<(usize, String, usize, f64)>> =
        std::collections::BTreeMap::new();
    for (idx, g) in app.library.genres.iter().enumerate() {
        if lokal_core::genre_taxonomy::is_noise_genre(&g.name) {
            continue;
        }
        let parent = lokal_core::genre_taxonomy::parent_genre(&g.name);
        if !q.is_empty()
            && !g.name.to_ascii_lowercase().contains(&q)
            && !parent.to_ascii_lowercase().contains(&q)
        {
            continue;
        }
        grouped
            .entry(parent)
            .or_default()
            .push((idx, g.name.clone(), g.track_indices.len(), g.total_duration_secs));
    }

    let mut sections = div().flex().flex_col().gap(px(22.0));
    for (parent_name, items) in grouped {
        let mut grid = div().flex().flex_row().flex_wrap().gap(px(14.0));
        let total_tracks: usize = items.iter().map(|i| i.2).sum();
        for (idx, name, count, dur_secs) in items {
            let tone = lokal_core::genre_taxonomy::genre_tone_for(&name);
            let meta = format!("{} tracks · {}", count, format_duration(dur_secs));
            grid = grid.child(
                div()
                    .id(("genre-card", idx))
                    .w(px(216.0))
                    .h(px(108.0))
                    .p(px(16.0))
                    .rounded(px(16.0))
                    .bg(genre_card_gradient(tone.highlight, tone.base))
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

        sections = sections.child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_baseline()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child(parent_name),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(p.muted)
                                .child(format!("{total_tracks} tracks")),
                        ),
                )
                .child(grid),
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
                .flex()
                .flex_row()
                .items_baseline()
                .justify_between()
                .child(
                    div()
                        .text_size(px(26.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child(format!("Genres ({})", app.library.genres.len())),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .child("Grouped by taxonomy · chromatic palette · filter with top search"),
                ),
        )
        .when(app.library.genres.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(13.5))
                    .text_color(p.muted)
                    .child("No genre tags found in your library yet."),
            )
        })
        .child(sections)
        .into_any_element()
}

pub fn render_radio(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.palette();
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
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.input_target = TextInputTarget::RadioSearch;
                                        this.text_selected_all = false;
                                        cx.notify();
                                    }),
                                )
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


pub fn render_settings(app: &mut LokalApp, window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    crate::settings_page::render_settings(app, window, cx)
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

