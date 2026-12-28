use crate::app::{LokalApp, NavPage, TextInputTarget, VideoFilter};
use crate::icons;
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
    let main_w: f32 = app.main_content_bounds.get().map(|b| f32::from(b.size.width)).unwrap_or(920.0);
    let lm = crate::design_tokens::LayoutMetrics::for_width(main_w);
    let rep = app.recap_report.clone();

    let mut period_bar = div().flex().flex_row().gap(px(8.0));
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
                        .text_size(px(11.0))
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
    let mut artists_col = div().flex().flex_col().gap(px(12.0));
    for (idx, a) in rep.top_artists.iter().enumerate() {
        let ratio = (a.plays as f32 / max_artist as f32).clamp(0.08, 1.0);
        let tint = accent_color_for_index(idx);
        artists_col = artists_col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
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
                                        .text_size(px(12.0))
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

    // Top Tracks (flat borderless rows matching Electron 24_recap_real.png)
    let mut tracks_col = div().flex().flex_col();
    for (idx, t) in rep.top_tracks.iter().enumerate() {
        let tint = accent_color_for_index(idx + 1);
        let play_idx = t.track_index;
        tracks_col = tracks_col.child(
            div()
                .id(("recap-track", idx))
                .px(px(8.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .border_b_1()
                .border_color(rgba(0xffffff0a))
                .hover(|s| s.bg(rgba(0xffffff0a)))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(ti) = play_idx {
                        this.play_list(vec![ti], 0, cx);
                    }
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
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
                        .text_size(px(12.0))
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
                .py(px(8.0))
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
        .track_scroll(&app.recap_scroll)
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            if this.recap_smooth.handle_wheel(ev, &this.recap_scroll, window) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(lm.page_px))
        .py(px(lm.page_py))
        .pb(px(if app.settings.player_bar_surface != "off" { crate::design_tokens::FLOATING_BAR_CLEARANCE } else { crate::design_tokens::SPACE_6 }))
        .flex()
        .flex_col()
        .gap(px(lm.section_gap))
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
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent)
                                .child("LISTENING RECAPS"),
                        )
                        .child(
                            div()
                                .text_size(px(24.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("Your listening eras"),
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
                    .p(px(32.0))
                    .rounded(px(16.0))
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
                            .text_size(px(34.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffffff))
                            .child(format!("{:.0} minutes of pure listening", rep.total_minutes)),
                    )
                    .child(
                        div()
                            .text_size(px(15.0))
                            .text_color(rgba(0xffffffdd))
                            .child(format!("Top Artist: {top_a}  ·  Top Track: {top_t}  ·  Top Genre: {top_g}")),
                    ),
            )
        })
        // Unified Ambient Hero Banner (4 quiet metric blocks + #1 Top Track artwork)
        .child({
            let hero_track = rep.top_tracks.first();
            let hero_art = hero_track.and_then(|t| t.artwork_path.as_deref());
            let hero_name = hero_track.map(|t| t.name.clone()).unwrap_or_else(|| "Keep listening".into());
            let hero_sub = hero_track.map(|t| t.subtitle.clone()).unwrap_or_default();
            div()
                .p(px(24.0))
                .rounded(px(16.0))
                .bg(gpui::linear_gradient(
                    135.0,
                    gpui::linear_color_stop(rgba(0xffffff09), 0.0),
                    gpui::linear_color_stop(rgba(0x111115cc), 1.0),
                ))
                .border_1()
                .border_color(rgba(0xffffff12))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(24.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        .child(
                            div()
                                .text_size(px(24.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child(format!("{} Recap", app.recap_period.label())),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(12.0))
                                .child(recap_stat("MINUTES", format!("{:.0} min", rep.total_minutes), format!("{:.1} hours", rep.total_minutes / 60.0), p.text, p))
                                .child(recap_stat("TRACKS", format!("{}", rep.unique_tracks), format!("{} plays", rep.total_plays), p.text, p))
                                .child(recap_stat("ARTISTS", format!("{}", rep.unique_artists), "Unique artists".into(), p.text, p))
                                .child(recap_stat("PEAK HOUR", peak_label, "Most active".into(), p.text, p)),
                        ),
                )
                .child(
                    div()
                        .w(px(164.0))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(artwork_box(hero_art, 156.0, 12.0, app.current_dominant, p))
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).truncate().child(hero_name))
                        .child(div().text_size(px(11.0)).text_color(p.muted).truncate().child(hero_sub)),
                )
        })
        .when(rep.total_plays == 0, |d| {
            d.child(
                div()
                    .p(px(32.0))
                    .rounded(px(16.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child("No plays recorded in this period yet — start playing tracks (or switch to All Time) to populate your Recap!"),
            )
        })
        .when(rep.total_plays > 0, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .pb(px(12.0))
                    .border_b_1()
                    .border_color(rgba(0xffffff0e))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.muted2)
                            .child("LISTENING CLOCK (24H LOCAL TIME)"),
                    )
                    .child(hour_bars),
            )
            .child(
                div()
                    .flex()
                    .when(lm.two_col_dashboard, |d| d.flex_row())
                    .when(!lm.two_col_dashboard, |d| d.flex_col())
                    .gap(px(lm.section_gap))
                    .child(
                        div()
                            .min_w_0()
                            .when(lm.two_col_dashboard, |d| d.flex_1())
                            .when(lm.recap_left_span == 10, |d| d.w(gpui::relative(10.0 / 24.0)))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.muted2)
                                    .child("TOP ARTISTS"),
                            )
                            .child(artists_col),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.muted2)
                                    .child("TOP TRACKS"),
                            )
                            .child(tracks_col),
                    ),
            )
            .when(!rep.top_genres.is_empty(), |d2| {
                d2.child(
                    div()
                        .pt(px(8.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.muted2)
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
    // 1:1 Electron `Genres.jsx`: use its own local `genre_search` instead of global `search_query`!
    let q = app.genre_search.trim().to_ascii_lowercase();
    let search_active = app.input_target == TextInputTarget::GenreSearch;
    let search_display = if app.genre_search.is_empty() {
        if search_active {
            "Filter genres…|".into()
        } else {
            "Filter genres…".into()
        }
    } else if search_active {
        format!("{}|", app.genre_search)
    } else {
        app.genre_search.clone()
    };

    let main_w: f32 = app
        .main_content_bounds
        .get()
        .map(|b| f32::from(b.size.width))
        .unwrap_or(1080.0);
    let avail_w = (main_w - 64.0).max(480.0);
    let cols = ((avail_w + 16.0) / 220.0).floor().clamp(2.0, 6.0) as usize;

    // 1:1 Electron `Genres.jsx`: single dense edge-to-edge chromatic grid sorted by track count
    // descending (then name), with "No genre" appended cleanly at the end when untagged tracks exist.
    #[derive(Clone)]
    struct GenreCardItem {
        idx: Option<usize>, // None = "No genre" bucket
        name: String,
        count: usize,
        dur_secs: f64,
        first_track: Option<usize>,
    }

    let mut cards: Vec<GenreCardItem> = app
        .library
        .genres
        .iter()
        .enumerate()
        .filter(|(_, g)| !lokal_core::genre_taxonomy::is_noise_genre(&g.name))
        .filter(|(_, g)| {
            if q.is_empty() {
                true
            } else {
                let parent = lokal_core::genre_taxonomy::parent_genre(&g.name);
                g.name.to_ascii_lowercase().contains(&q)
                    || parent.to_ascii_lowercase().contains(&q)
            }
        })
        .map(|(idx, g)| GenreCardItem {
            idx: Some(idx),
            name: g.name.clone(),
            count: g.track_indices.len(),
            dur_secs: g.total_duration_secs,
            first_track: g.track_indices.first().copied(),
        })
        .collect();

    cards.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    let untagged_count = app.library.no_genre_track_indices.len();
    let show_no_genre = untagged_count > 0
        && (q.is_empty() || "no genre".contains(&q) || "untagged".contains(&q));
    if show_no_genre {
        let untagged_dur: f64 = app
            .library
            .no_genre_track_indices
            .iter()
            .filter_map(|&i| app.library.tracks.get(i))
            .map(|t| t.duration_secs.max(0.0))
            .sum();
        cards.push(GenreCardItem {
            idx: None,
            name: "No genre".to_string(),
            count: untagged_count,
            dur_secs: untagged_dur,
            first_track: app.library.no_genre_track_indices.first().copied(),
        });
    }

    let total_visible_genres = cards.len();
    let card_w = ((avail_w - 16.0 * (cols.saturating_sub(1) as f32)) / cols.max(1) as f32).max(160.0);
    let card_h = (card_w * 0.91).clamp(152.0, 210.0);
    let mut sections = div().w_full().flex().flex_col().gap(px(16.0));
    for chunk in cards.chunks(cols) {
        let mut row = div().w_full().flex().flex_row().gap(px(16.0));
        for (slot, item) in chunk.iter().enumerate() {
            let track_word = if item.count == 1 { "track" } else { "tracks" };
            let meta = format!("{} {}", item.count, track_word);
            let (bg_grad, watermark_icon, is_italic) = if item.idx.is_some() {
                let tone = lokal_core::genre_taxonomy::genre_tone_for(&item.name);
                (
                    genre_card_gradient(tone.highlight, tone.base),
                    icons::genre_watermark_icon(tone.icon),
                    tone.italic,
                )
            } else {
                (
                    genre_card_gradient(
                        lokal_core::model::RgbColor { r: 0x35, g: 0x38, b: 0x42 },
                        lokal_core::model::RgbColor { r: 0x1c, g: 0x1e, b: 0x25 },
                    ),
                    icons::GENRE_QUEUE_MUSIC,
                    false,
                )
            };
            let nav_idx = item.idx;
            let first_track = item.first_track;
            let card_id = item.idx.unwrap_or(1_000_000 + slot);

            let mut title_el = div()
                .text_size(px(20.0))
                .font_weight(FontWeight::EXTRA_BOLD)
                .line_height(px(22.0))
                .text_color(rgb(0xffffff))
                .child(item.name.clone());
            if is_italic {
                title_el = title_el.italic();
            }

            row = row.child(
                div()
                    .id(("genre-card", card_id))
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h(px(card_h))
                    .p(px(16.0))
                    .rounded(px(16.0))
                    .overflow_hidden()
                    .bg(bg_grad)
                    .cursor_pointer()
                    .hover(|s| s.border_1().border_color(rgba(0xffffff55)))
                    .on_click(cx.listener(move |this, _, _, cx| match nav_idx {
                        Some(idx) => this.navigate(NavPage::GenreDetail(idx), cx),
                        None => this.navigate(NavPage::NoGenreDetail, cx),
                    }))
                    // Top 1px hairline highlight matching Electron Genres.jsx
                    .child(
                        div()
                            .absolute()
                            .top(px(0.0))
                            .left(px(0.0))
                            .right(px(0.0))
                            .h(px(1.0))
                            .bg(rgba(0xffffff36)),
                    )
                    // Material Rounded watermark icon rotated -0.18 rad bottom-right
                    .child(
                        div()
                            .absolute()
                            .right(px(-16.0))
                            .bottom(px(-20.0))
                            .opacity(0.19)
                            .child(icons::icon(watermark_icon, 112.0, rgb(0xffffff))),
                    )
                    .child(
                        div()
                            .relative()
                            .h_full()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .child(title_el)
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .px(px(12.0))
                                            .py(px(4.0))
                                            .rounded(px(999.0))
                                            .bg(rgba(0xffffff21))
                                            .border_1()
                                            .border_color(rgba(0xffffff38))
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(0xffffff))
                                            .truncate()
                                            .child(meta),
                                    )
                                    .when_some(first_track, |d, ft| {
                                        d.child(
                                            div()
                                                .id(("genre-play-btn", card_id))
                                                .w(px(36.0))
                                                .h(px(36.0))
                                                .rounded(px(999.0))
                                                .bg(rgba(0x00000057))
                                                .border_1()
                                                .border_color(rgba(0xffffff3d))
                                                .hover(|s| s.bg(rgba(0x000000aa)))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .flex_shrink_0()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        let list = match nav_idx {
                                                            Some(idx) => this
                                                                .library
                                                                .genres
                                                                .get(idx)
                                                                .map(|g| g.track_indices.clone())
                                                                .unwrap_or_default(),
                                                            None => this.library.no_genre_track_indices.clone(),
                                                        };
                                                        if !list.is_empty() {
                                                            this.queue.set_queue(list, 0);
                                                        }
                                                        this.start_track_index(ft, cx);
                                                    }),
                                                )
                                                .child(icons::icon(icons::PLAY, 14.0, rgb(0xffffff))),
                                        )
                                    }),
                            ),
                    ),
            );
        }
        for _ in chunk.len()..cols {
            row = row.child(div().flex_1().min_w_0());
        }
        sections = sections.child(row);
    }

    div()
        .id("genres-scroll")
        .track_scroll(&app.genres_scroll)
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            if this.genres_smooth.handle_wheel(ev, &this.genres_scroll, window) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(32.0))
        .py(px(24.0))
        .pb(px(if app.settings.player_bar_surface != "off" { 104.0 } else { 32.0 }))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .w_full()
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
                                .text_size(px(24.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child(format!("Genres ({})", app.library.genres.len())),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child("Multi-genre taxonomy across your entire library"),
                        ),
                )
                .child(
                    div()
                        .id("genre-search-box")
                        .w(px(240.0))
                        .h(px(34.0))
                        .px(px(12.0))
                        .rounded(px(999.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if search_active { p.accent } else { p.border })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.input_target = TextInputTarget::GenreSearch;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
                        .child(icons::icon(icons::SEARCH, 13.0, p.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.0))
                                .text_color(if app.genre_search.is_empty() {
                                    p.muted
                                } else {
                                    p.text
                                })
                                .truncate()
                                .child(search_display),
                        )
                        .when(!app.genre_search.is_empty(), |d| {
                            d.child(
                                div()
                                    .id("genre-search-clear")
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.genre_search.clear();
                                            cx.notify();
                                        }),
                                    )
                                    .child(icons::icon(icons::CLOSE, 12.0, p.muted)),
                            )
                        }),
                ),
        )
        .when(total_visible_genres == 0 && !show_no_genre, |d| {
            d.child(
                div()
                    .py(px(24.0))
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child(if app.genre_search.is_empty() {
                        "No genre tags found in your library yet."
                    } else {
                        "No genres match your filter."
                    }),
            )
        })
        .child(sections)
        .into_any_element()
}

pub fn render_radio(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    use crate::app::RadioTab;
    use lokal_core::radio::RADIO_COUNTRIES;

    let p = app.palette();
    let search_active = app.input_target == TextInputTarget::RadioSearch;
    let search_display = if app.radio_search.is_empty() {
        if search_active {
            "Search stations…|".into()
        } else {
            "Search stations…".into()
        }
    } else if search_active {
        format!("{}|", app.radio_search)
    } else {
        app.radio_search.clone()
    };

    let has_catalog = !app.user_radio_catalog.is_empty();
    let active_tab = if app.radio_show_favorites {
        RadioTab::Favorites
    } else {
        app.radio_tab
    };

    let mut stations: Vec<lokal_core::settings::RadioStation> = match active_tab {
        RadioTab::Catalog => app.user_radio_catalog.clone(),
        RadioTab::Favorites => app.settings.favorite_stations.clone(),
        RadioTab::Explore => app.radio_stations.clone(),
    };

    let q_lc = app.radio_search.trim().to_ascii_lowercase();
    if active_tab != RadioTab::Explore && !q_lc.is_empty() {
        stations.retain(|s| {
            s.name.to_ascii_lowercase().contains(&q_lc)
                || s.tags.to_ascii_lowercase().contains(&q_lc)
                || s.country.to_ascii_lowercase().contains(&q_lc)
        });
    }
    if app.radio_lossless_only {
        stations.retain(|s| s.lossless);
    }

    let mut tabs = div().flex().flex_row().flex_wrap().items_center().gap(px(8.0));
    if has_catalog {
        tabs = tabs.child(
            pill_button(
                format!("My Stations ({})", app.user_radio_catalog.len()),
                active_tab == RadioTab::Catalog,
                p,
            )
            .id("radio-tab-catalog")
            .on_click(cx.listener(|this, _, _, cx| {
                this.radio_show_favorites = false;
                this.radio_tab = RadioTab::Catalog;
                this.poll_radio_now_playing(true);
                cx.notify();
            })),
        );
    }
    tabs = tabs
        .child(
            pill_button("Explore", active_tab == RadioTab::Explore, p)
                .id("radio-tab-explore")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.radio_show_favorites = false;
                    this.radio_tab = RadioTab::Explore;
                    if this.radio_stations.is_empty() {
                        this.load_radio_stations(cx);
                    }
                    cx.notify();
                })),
        )
        .child(
            pill_button(
                format!("Favorites ({})", app.settings.favorite_stations.len()),
                active_tab == RadioTab::Favorites,
                p,
            )
            .id("radio-tab-favs")
            .on_click(cx.listener(|this, _, _, cx| {
                this.radio_show_favorites = true;
                this.radio_tab = RadioTab::Favorites;
                cx.notify();
            })),
        )
        .child(
            pill_button("Lossless only", app.radio_lossless_only, p)
                .id("radio-lossless-toggle")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.radio_lossless_only = !this.radio_lossless_only;
                    cx.notify();
                })),
        );

    let mut country_pills = div().flex().flex_row().flex_wrap().items_center().gap(px(4.0));
    if active_tab == RadioTab::Explore {
        for (i, &(code, label)) in RADIO_COUNTRIES.iter().take(7).enumerate() {
            let active = app.radio_country == code;
            let code_s = code.to_string();
            country_pills = country_pills.child(
                pill_button(label, active, p)
                    .id(("radio-country", i))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.radio_country = code_s.clone();
                        this.load_radio_stations(cx);
                    })),
            );
        }
    }

    let mut genre_pills = div().flex().flex_row().flex_wrap().gap(px(8.0));
    if active_tab == RadioTab::Explore {
        for (idx, &g) in RADIO_GENRES.iter().enumerate() {
            let active = app.radio_genre == g;
            let g_str = g.to_string();
            genre_pills = genre_pills.child(
                pill_button(g, active, p)
                    .id(("radio-genre", idx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.radio_genre = g_str.clone();
                        this.load_radio_stations(cx);
                    })),
            );
        }
    }

    let mut list_card = div()
        .w_full()
        .rounded(px(16.0))
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .p(px(8.0))
        .flex()
        .flex_col()
        .gap(px(2.0));

    for (idx, st) in stations.iter().enumerate() {
        let is_selected = app
            .active_station
            .as_ref()
            .map(|a| a.id == st.id)
            .unwrap_or(false);
        let is_playing_here =
            is_selected && app.snapshot.status == lokal_core::model::PlaybackStatus::Playing;
        let is_fav = app.settings.favorite_stations.iter().any(|f| f.id == st.id);
        let live = app.radio_now_playing.get(&st.id);
        let live_line = live.map(|n| n.display_line()).unwrap_or_default();
        let subtitle = if !live_line.is_empty() {
            live_line
        } else if let Some(ref desc) = st.description {
            desc.clone()
        } else {
            "Current track unavailable".to_string()
        };
        let song_art = live.and_then(|n| n.cover_url.as_deref());
        let primary_art = song_art.or(st.favicon.as_deref());
        let show_corner_logo = song_art.is_some() && st.favicon.is_some();
        let quality_lbl = if st.lossless {
            format!("{} · Lossless", st.codec)
        } else if st.bitrate > 0 {
            format!("{} · {} kbps", st.codec, st.bitrate)
        } else {
            st.codec.clone()
        };
        let st_play = st.clone();
        let st_fav = st.clone();
        let tint = accent_color_for_index(idx);

        list_card = list_card.child(
            div()
                .id(("radio-row", idx))
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(12.0))
                .bg(if is_selected { p.accent_dim } else { rgba(0x00000000) })
                .hover(move |s| s.bg(if is_selected { p.accent_dim } else { p.surface2 }))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if is_selected {
                        this.toggle_play_pause(cx);
                    } else {
                        this.play_radio_station(st_play.clone(), cx);
                    }
                }))
                .child(
                    div()
                        .relative()
                        .w(px(48.0))
                        .h(px(48.0))
                        .flex_shrink_0()
                        .child(artwork_box(primary_art, 48.0, 12.0, tint, p))
                        .when(show_corner_logo, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .right(px(0.0))
                                    .bottom(px(0.0))
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .rounded(px(4.0))
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(p.surface)
                                    .child(artwork_box(st.favicon.as_deref(), 16.0, 4.0, tint, p)),
                            )
                        }),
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
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_selected { p.accent } else { p.text })
                                .truncate()
                                .child(st.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(p.muted)
                                .truncate()
                                .child(subtitle),
                        ),
                )
                .child(
                    div()
                        .w(px(120.0))
                        .flex_shrink_0()
                        .flex()
                        .justify_end()
                        .text_size(px(11.0))
                        .text_color(p.muted2)
                        .child(quality_lbl),
                )
                .child(
                    div()
                        .id(("radio-fav-btn", idx))
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded(px(999.0))
                        .hover(|s| s.bg(p.surface3))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_favorite_station(st_fav.clone(), cx);
                            }),
                        )
                        .child(icons::icon(
                            if is_fav { icons::HEART_FILLED } else { icons::HEART },
                            15.0,
                            if is_fav { p.accent } else { p.muted },
                        )),
                )
                .child(
                    div()
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded(px(999.0))
                        .bg(if is_playing_here { p.accent } else { p.surface2 })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(
                            if is_playing_here { icons::PAUSE } else { icons::PLAY },
                            13.0,
                            if is_playing_here { p.accent_fg } else { p.text },
                        )),
                ),
        );
    }

    div()
        .id("radio-scroll")
        .track_scroll(&app.radio_scroll)
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            if this.radio_smooth.handle_wheel(ev, &this.radio_scroll, window) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(32.0))
        .py(px(24.0))
        .pb(px(if app.settings.player_bar_surface != "off" { 104.0 } else { 32.0 }))
        .flex()
        .flex_col()
        .gap(px(16.0))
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
                                .text_size(px(24.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("Stations"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(p.muted)
                                .child("Live radio with broadcaster covers & adaptive Now Playing"),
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
                                .id("radio-search-box")
                                .w(px(240.0))
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(if search_active { p.accent } else { p.border })
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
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
                                .child(icons::icon(icons::SEARCH, 13.0, p.muted))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(12.0))
                                        .text_color(if app.radio_search.is_empty() { p.muted } else { p.text })
                                        .truncate()
                                        .child(search_display),
                                ),
                        )
                        .child(
                            div()
                                .id("radio-refresh-btn")
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.radio_tab == RadioTab::Explore {
                                        this.load_radio_stations(cx);
                                    } else {
                                        this.poll_radio_now_playing(true);
                                        cx.notify();
                                    }
                                }))
                                .child(if app.radio_loading { "Loading…" } else { "Refresh" }),
                        ),
                ),
        )
        .child(tabs)
        .when(active_tab == RadioTab::Explore, |d| d.child(country_pills).child(genre_pills))
        .when(active_tab == RadioTab::Explore && app.radio_loading, |d| {
            d.child(
                div()
                    .py(px(24.0))
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child("Fetching live stations from Radio Browser…"),
            )
        })
        .when(stations.is_empty() && !(active_tab == RadioTab::Explore && app.radio_loading), |d| {
            d.child(
                div()
                    .py(px(32.0))
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child(if active_tab == RadioTab::Favorites {
                        "No favorite stations yet."
                    } else {
                        "No stations match this filter."
                    }),
            )
        })
        .when(!stations.is_empty() && !(active_tab == RadioTab::Explore && app.radio_loading), |d| {
            d.child(list_card)
        })
        .into_any_element()
}

pub fn render_videos(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.palette();
    let q = app.video_search.trim().to_ascii_lowercase();
    let search_active = app.input_target == TextInputTarget::VideoSearch;
    let search_display = if app.video_search.is_empty() {
        if search_active {
            "Search videos, songs, or artists…|".into()
        } else {
            "Search videos, songs, or artists…".into()
        }
    } else if search_active {
        format!("{}|", app.video_search)
    } else {
        app.video_search.clone()
    };

    #[derive(Clone)]
    enum VideoEntry {
        Downloaded(lokal_core::music_video::DownloadedMusicVideo),
        Saved(lokal_core::music_video::SavedMusicVideo),
    }

    let mut entries = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();
    if matches!(app.video_filter, VideoFilter::All | VideoFilter::Downloaded) {
        for d in &app.downloaded_videos {
            if !q.is_empty()
                && !d.meta.title.to_ascii_lowercase().contains(&q)
                && !d.meta.artist.to_ascii_lowercase().contains(&q)
            {
                continue;
            }
            seen_ids.insert(d.video_id.clone());
            entries.push(VideoEntry::Downloaded(d.clone()));
        }
    }
    if matches!(app.video_filter, VideoFilter::All | VideoFilter::Saved) {
        for s in &app.saved_videos {
            if app.video_filter == VideoFilter::All && seen_ids.contains(&s.meta.video_id) {
                continue;
            }
            if !q.is_empty()
                && !s.meta.title.to_ascii_lowercase().contains(&q)
                && !s.meta.artist.to_ascii_lowercase().contains(&q)
            {
                continue;
            }
            entries.push(VideoEntry::Saved(s.clone()));
        }
    }

    let main_w: f32 = app
        .main_content_bounds
        .get()
        .map(|b| f32::from(b.size.width))
        .unwrap_or(1080.0);
    let avail_w = (main_w - 64.0).max(480.0);
    let cols = ((avail_w + 16.0) / 310.0).floor().clamp(2.0, 4.0) as usize;
    let card_w = ((avail_w - 16.0 * (cols.saturating_sub(1) as f32)) / cols.max(1) as f32).max(200.0);
    let thumb_h = (card_w * 9.0 / 16.0).clamp(124.0, 204.0);
    let dl_count = app.downloaded_videos.len();
    let saved_count = app.saved_videos.len();
    let hovered_id = app.video_hover_preview.hovered_video_id.clone();
    let local_preview_frame = app.video_hover_preview.current_frame();
    let storyboard_idx = app.video_hover_preview.storyboard_index();

    let mut grid = div().w_full().flex().flex_col().gap(px(24.0));
    for (r_idx, chunk) in entries.chunks(cols).enumerate() {
        let mut row = div().w_full().flex().flex_row().gap(px(16.0));
        for (c_idx, entry) in chunk.iter().enumerate() {
            let idx = r_idx * cols + c_idx;
            let (meta, is_dl, local_path_opt) = match entry {
                VideoEntry::Downloaded(d) => (d.meta.clone(), true, Some(d.file_path.clone())),
                VideoEntry::Saved(s) => (s.meta.clone(), false, None),
            };
            let is_active = app
                .active_video
                .as_ref()
                .map(|v| v.meta.video_id == meta.video_id && app.show_music_video)
                .unwrap_or(false);
            let is_hovered = hovered_id.as_deref() == Some(meta.video_id.as_str());
            let thumb_url = if !meta.thumbnail.trim().is_empty() {
                meta.thumbnail.clone()
            } else {
                format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", meta.video_id)
            };
            let display_thumb = if is_hovered && local_path_opt.is_none() {
                if let Some(sb) = storyboard_idx {
                    format!("https://i.ytimg.com/vi/{}/hq{sb}.jpg", meta.video_id)
                } else {
                    thumb_url.clone()
                }
            } else {
                thumb_url.clone()
            };
            let entry_click = entry.clone();
            let dur_txt = format_duration(meta.duration);
            let vid_for_hover = meta.video_id.clone();
            let lp_for_hover = local_path_opt.clone();
            let dur_for_hover = meta.duration;

            let media_inner: AnyElement = if is_hovered && local_path_opt.is_some() {
                if let Some(ref frame) = local_preview_frame {
                    use gpui::StyledImage;
                    gpui::img(frame.clone())
                        .w(px(card_w))
                        .h(px(thumb_h))
                        .rounded(px(12.0))
                        .object_fit(gpui::ObjectFit::Cover)
                        .into_any_element()
                } else {
                    crate::widgets::artwork_rect_box(
                        Some(display_thumb.as_str()),
                        card_w,
                        thumb_h,
                        12.0,
                        accent_color_for_index(idx),
                        p,
                    )
                }
            } else {
                crate::widgets::artwork_rect_box(
                    Some(display_thumb.as_str()),
                    card_w,
                    thumb_h,
                    12.0,
                    accent_color_for_index(idx),
                    p,
                )
            };

            row = row.child(
                div()
                    .id(("video-card", idx))
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.video_hover_preview.set_hover(
                                Some(vid_for_hover.clone()),
                                lp_for_hover.clone(),
                                dur_for_hover,
                            );
                        } else if this.video_hover_preview.hovered_video_id.as_deref()
                            == Some(vid_for_hover.as_str())
                        {
                            this.video_hover_preview.set_hover(None, None, 0.0);
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| match &entry_click {
                        VideoEntry::Downloaded(d) => this.play_downloaded_video(d.clone(), cx),
                        VideoEntry::Saved(s) => this.play_saved_video(s.clone(), cx),
                    }))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(thumb_h))
                            .rounded(px(12.0))
                            .overflow_hidden()
                            .bg(p.surface)
                            .border_1()
                            .border_color(if is_active {
                                p.accent
                            } else if is_hovered {
                                rgba(0xffffff55)
                            } else {
                                p.border
                            })
                            .child(media_inner)
                            .when(is_active, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(px(8.0))
                                        .left(px(8.0))
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .bg(p.accent)
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.accent_fg)
                                        .child("Playing"),
                                )
                            })
                            .when(is_dl, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left(px(8.0))
                                        .bottom(px(8.0))
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0x000000cc))
                                        .text_size(px(11.0))
                                        .text_color(rgb(0xffffff))
                                        .child("Downloaded"),
                                )
                            })
                            .when(meta.duration > 0.0, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .right(px(8.0))
                                        .bottom(px(8.0))
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0x000000cc))
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(0xffffff))
                                        .child(dur_txt),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if is_active { p.accent } else { p.text })
                                    .truncate()
                                    .child(meta.title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(meta.artist),
                            ),
                    ),
            );
        }
        for _ in chunk.len()..cols {
            row = row.child(div().flex_1().min_w_0());
        }
        grid = grid.child(row);
    }

    div()
        .id("videos-scroll")
        .track_scroll(&app.videos_scroll)
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            if this.videos_smooth.handle_wheel(ev, &this.videos_scroll, window) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(32.0))
        .py(px(24.0))
        .pb(px(if app.settings.player_bar_surface != "off" { 104.0 } else { 32.0 }))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .w_full()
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
                                .text_size(px(24.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("Videos"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child(format!(
                                    "{} music videos · {dl_count} downloaded",
                                    dl_count + saved_count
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
                            pill_button(
                                if app.library_video_scan_busy {
                                    "Scanning…"
                                } else {
                                    "Find videos for my library"
                                },
                                app.library_video_scan_busy,
                                p,
                            )
                            .id("videos-scan-lib-btn")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.find_videos_for_library(cx);
                            })),
                        )
                        .when(app.current_track().is_some(), |d| {
                            d.child(
                                pill_button("Find current", false, p)
                                    .id("videos-find-current-btn")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_music_video_for_current_track(cx);
                                    })),
                            )
                        }),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            pill_button(
                                format!("All Videos ({})", dl_count + saved_count),
                                app.video_filter == VideoFilter::All,
                                p,
                            )
                            .id("vid-filter-all")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.video_filter = VideoFilter::All;
                                cx.notify();
                            })),
                        )
                        .child(
                            pill_button(
                                format!("Saved ({saved_count})"),
                                app.video_filter == VideoFilter::Saved,
                                p,
                            )
                            .id("vid-filter-saved")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.video_filter = VideoFilter::Saved;
                                cx.notify();
                            })),
                        )
                        .child(
                            pill_button(
                                format!("Downloaded ({dl_count})"),
                                app.video_filter == VideoFilter::Downloaded,
                                p,
                            )
                            .id("vid-filter-dl")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.video_filter = VideoFilter::Downloaded;
                                cx.notify();
                            })),
                        ),
                )
                .child(
                    div()
                        .id("video-search-box")
                        .w(px(260.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(999.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(if search_active { p.accent } else { p.border })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.input_target = TextInputTarget::VideoSearch;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
                        .child(icons::icon(icons::SEARCH, 13.0, p.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.0))
                                .text_color(if app.video_search.is_empty() {
                                    p.muted
                                } else {
                                    p.text
                                })
                                .truncate()
                                .child(search_display),
                        ),
                ),
        )
        .when(entries.is_empty(), |d| {
            d.child(
                div()
                    .py(px(32.0))
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child("No music videos match this view yet. Click Find videos for my library to discover matches."),
            )
        })
        .when(!entries.is_empty(), |d| d.child(grid))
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
        .p(px(12.0))
        .rounded(px(12.0))
        .bg(rgba(0x00000038))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(11.0))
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
        .child(div().text_size(px(12.0)).text_color(p.muted).child(sub))
        .into_any_element()
}

