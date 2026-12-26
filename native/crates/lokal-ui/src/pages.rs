use crate::app::{HomeTab, LokalApp, NavPage};
use crate::theme::{ThemePalette, mix_card_gradient, rgb_with_alpha};
use crate::widgets::{
    accent_color_for_index, artwork_box, bounds_tracker, mix_collage, pill_button, quality_badge,
    spectrum_bars,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    Animation, AnimationExt, AnyElement, Context, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
    rgba, uniform_list,
};
use lokal_core::dsp::{EQ_LABELS, EqPreset};
use lokal_core::library::QualityFilter;
use lokal_core::model::{MixCard, PlaybackStatus, QualityTier, format_duration};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub fn render_home(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.palette();

    let mut content = div()
        .id("home-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(28.0))
        .py(px(18.0))
        .pb(px(28.0))
        .flex()
        .flex_col()
        .gap(px(22.0));

    // Optional Greeting Header (OFF by default to match clean Electron Home; toggleable in Settings)
    if app.settings.show_home_greeting {
        let msg = lokal_core::greeting::personalized_home_messages(
            &app.play_history,
            &app.library.id_to_index,
            &app.library.tracks,
        );
        content = content.child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child(msg.headline),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(p.muted)
                        .child(msg.subheader),
                ),
        );
    }

    // Segmented Sub-tab pill bar (1:1 Electron Home.jsx: LOCAL | DISCOVERY | FLOW | RELEASES | HISTORY)
    content = content.child(
        div().flex().flex_row().child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .p(px(3.0))
                .rounded(px(9.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
            .child(
                home_seg_tab("LOCAL", app.home_tab == HomeTab::Overview, p)
                    .id("home-tab-local")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeTab::Overview;
                        this.page_fade_anim = 0.0;
                        cx.notify();
                    })),
            )
            .child(
                home_seg_tab("DISCOVERY", app.home_tab == HomeTab::Discovery, p)
                    .id("home-tab-discovery")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeTab::Discovery;
                        this.page_fade_anim = 0.0;
                        cx.notify();
                    })),
            )
            .child(
                home_seg_tab("FLOW", app.home_tab == HomeTab::Flow, p)
                    .id("home-tab-flow")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeTab::Flow;
                        this.page_fade_anim = 0.0;
                        if this.flow_preview_indices.is_empty() {
                            this.recompute_flow_preview();
                        }
                        cx.notify();
                    })),
            )
            .child(
                home_seg_tab("RELEASES", app.home_tab == HomeTab::Releases, p)
                    .id("home-tab-releases")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeTab::Releases;
                        this.page_fade_anim = 0.0;
                        cx.notify();
                    })),
            )
            .child(
                home_seg_tab("HISTORY", app.home_tab == HomeTab::History, p)
                    .id("home-tab-history")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeTab::History;
                        this.page_fade_anim = 0.0;
                        cx.notify();
                    })),
            ),
        ),
    );

    if app.home_tab == HomeTab::Flow {
        content = content.child(crate::flow_page::render_flow_tab(app, p, cx));
        return home_tab_transition(content.into_any_element(), HomeTab::Flow);
    }

    if app.home_tab == HomeTab::Discovery {
        use lokal_core::discovery::DiscoveryProvider;
        let mut prov_bar = div().flex().flex_row().items_center().gap(px(6.0)).flex_wrap();
        for prov in DiscoveryProvider::ALL {
            let active = app.discovery_provider == prov;
            prov_bar = prov_bar.child(
                pill_button(prov.label(), active, p)
                    .id(("disc-prov-pill", prov as usize))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_discovery_provider(prov, cx);
                    })),
            );
        }
        prov_bar = prov_bar.child(
            div()
                .id("disc-refresh-btn")
                .px(px(12.0))
                .py(px(5.0))
                .rounded(px(999.0))
                .bg(p.accent)
                .text_size(px(11.5))
                .font_weight(FontWeight::BOLD)
                .text_color(p.accent_fg)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.refresh_discovery_feed(cx);
                }))
                .child(if app.discovery_loading { "Loading…" } else { "↻ Refresh Feed" }),
        );
        content = content
            .child(section_label("DISCOVERY FEED (PERSISTENT CACHE)", p))
            .child(prov_bar);

        if let Some(ref feed) = app.discovery_feed {
            if let Some(ref err) = feed.error {
                content = content.child(
                    div()
                        .p(px(16.0))
                        .rounded(px(12.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.orange)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(div().text_size(px(12.5)).text_color(p.text).child(err.clone()))
                        .child(
                            pill_button("Open Integrations", true, p)
                                .id("disc-open-settings")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings_tab = crate::app::SettingsTab::Integrations;
                                    this.navigate(NavPage::Settings, cx);
                                })),
                        ),
                );
            }
            if !feed.mixes.is_empty() {
                let mut shelf_row = div().flex().flex_row().flex_wrap().gap(px(12.0));
                for (si, shelf) in feed.mixes.iter().enumerate() {
                    shelf_row = shelf_row.child(
                        div()
                            .id(("disc-shelf", si))
                            .w(px(210.0))
                            .p(px(14.0))
                            .rounded(px(14.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(div().text_size(px(13.5)).font_weight(FontWeight::BOLD).text_color(p.text).truncate().child(shelf.title.clone()))
                            .child(div().text_size(px(11.0)).text_color(p.muted).child(shelf.subtitle.clone())),
                    );
                }
                content = content.child(section_label("MIXES & SHELVES", p)).child(shelf_row);
            }
            if !feed.quick_picks.is_empty() {
                let mut picks_col = div().flex().flex_col().gap(px(5.0));
                for (pi, tr) in feed.quick_picks.iter().take(12).enumerate() {
                    let q_search = format!("{} {}", tr.artist, tr.title);
                    picks_col = picks_col.child(
                        div()
                            .id(("disc-pick", pi))
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(9.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .hover(move |s| s.bg(p.surface2))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.online_query = q_search.clone();
                                this.navigate(NavPage::Online, cx);
                            }))
                            .flex()
                            .flex_row()
                            .justify_between()
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(tr.title.clone()))
                            .child(div().text_size(px(11.5)).text_color(p.muted).child(tr.artist.clone())),
                    );
                }
                content = content.child(section_label("QUICK PICKS", p)).child(picks_col);
            }
            if !feed.artists.is_empty() {
                let mut a_row = div().flex().flex_row().flex_wrap().gap(px(8.0));
                for (ai, art) in feed.artists.iter().take(12).enumerate() {
                    let name = art.name.clone();
                    a_row = a_row.child(
                        div()
                            .id(("disc-art", ai))
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(999.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .text_size(px(12.0))
                            .text_color(p.text)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.surface2).border_color(p.accent))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.navigate_to_artist_name(&name, cx);
                            }))
                            .child(format!("{} · {}", art.name, art.subtitle)),
                    );
                }
                content = content.child(section_label("TOP ARTISTS", p)).child(a_row);
            }
        } else {
            content = content.child(
                div()
                    .p(px(20.0))
                    .rounded(px(14.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child("No cached feed for this provider yet. Click \"↻ Refresh Feed\" or configure credentials in Settings → Integrations."),
            );
        }
        if !app.library.mixes.is_empty() {
            content = content
                .child(section_label("FRESH FROM YOUR LIBRARY", p))
                .child(render_mix_cards(app, p, cx));
        }
        return home_tab_transition(content.into_any_element(), HomeTab::Discovery);
    }

    if app.home_tab == HomeTab::Releases {
        let mut sorted: Vec<usize> = (0..app.library.albums.len()).collect();
        sorted.sort_by(|&a, &b| {
            let ya = app.library.albums[a].year.unwrap_or(0);
            let yb = app.library.albums[b].year.unwrap_or(0);
            yb.cmp(&ya)
        });
        let mut grid = div().flex().flex_row().flex_wrap().gap(px(14.0));
        for idx in sorted.into_iter().take(24) {
            let Some(alb) = app.library.albums.get(idx) else {
                continue;
            };
            let title = alb.name.clone();
            let artist = alb.artist.clone();
            let year = alb.year.map(|y| y.to_string()).unwrap_or_default();
            let art = alb.artwork_path.clone();
            let tint = accent_color_for_index(idx);
            grid = grid.child(
                div()
                    .id(("rel-alb", idx))
                    .w(px(172.0))
                    .p(px(10.0))
                    .rounded(px(14.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .hover(move |s| s.bg(p.surface2).border_color(p.border2))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate(NavPage::AlbumDetail(idx), cx);
                    }))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(artwork_box(art.as_deref(), 150.0, 10.0, tint, p))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).truncate().child(title))
                            .child(div().text_size(px(11.0)).text_color(p.muted).truncate().child(if year.is_empty() { artist } else { format!("{artist} · {year}") })),
                    ),
            );
        }
        content = content.child(section_label("RECENT RELEASES & ALBUMS", p)).child(grid);
        return home_tab_transition(content.into_any_element(), HomeTab::Releases);
    }

    if app.home_tab == HomeTab::History {
        let mut hist_col = div().flex().flex_col().gap(px(6.0));
        let recent = app.recap_report.recent_track_indices.clone();
        if recent.is_empty() {
            hist_col = hist_col.child(
                div()
                    .p(px(24.0))
                    .rounded(px(14.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child("No recent listening history yet — play a track to see your history here."),
            );
        } else {
            for (pos, &tidx) in recent.iter().enumerate() {
                let Some(t) = app.library.tracks.get(tidx) else {
                    continue;
                };
                let title = t.title.clone();
                let artist = t.artist.clone();
                let album = t.album.clone();
                let art = t.artwork_path.clone();
                let dur = format_duration(t.duration_secs);
                let tier = t.quality_tier;
                let tint = accent_color_for_index(tidx);
                let recent_clone = recent.clone();
                hist_col = hist_col.child(
                    div()
                        .id(("hist-row", pos))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(10.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .hover(move |s| s.bg(p.surface2))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.play_list(recent_clone.clone(), pos, cx);
                        }))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .child(artwork_box(art.as_deref(), 40.0, 6.0, tint, p))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(p.text).truncate().child(title))
                                .child(div().text_size(px(11.5)).text_color(p.muted).truncate().child(format!("{artist} · {album}"))),
                        )
                        .child(quality_badge(tier, p))
                        .child(div().text_size(px(12.0)).text_color(p.muted).child(dur)),
                );
            }
        }
        content = content.child(hist_col);
        return home_tab_transition(content.into_any_element(), HomeTab::History);
    }

    // Empty library onboarding card
    if app.library.tracks.is_empty() {
        content = content.child(render_empty_onboarding(app, p, cx));
        return home_tab_transition(content.into_any_element(), HomeTab::Overview);
    }

    // 3D iTunes Cover Flow showcase (1:1 Electron CoverFlow.jsx — zero box/border clutter)
    content = content.child(crate::cover_flow_view::render_cover_flow(app, p, cx));

    // RECENTLY ADDED track table (1:1 Electron Home.jsx)
    let mut recent_indices: Vec<usize> = (0..app.library.tracks.len()).collect();
    recent_indices.sort_by(|&a, &b| {
        app.library.tracks[b]
            .added_at
            .cmp(&app.library.tracks[a].added_at)
    });
    recent_indices.truncate(15);

    if !recent_indices.is_empty() {
        let play_all_list = recent_indices.clone();
        let mut table = div().flex().flex_col().gap(px(2.0));
        // Header row
        table = table.child(
            div()
                .px(px(12.0))
                .py(px(6.0))
                .border_b_1()
                .border_color(p.border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.muted2)
                .child(div().w(px(26.0)).text_right().child("#"))
                .child(div().flex_1().min_w_0().child("TITLE"))
                .child(div().w(px(220.0)).child("ALBUM"))
                .child(div().w(px(56.0)).text_right().child("TIME"))
                .child(div().w(px(26.0))),
        );

        let cur_idx = app.current_track_index;
        for (pos, &tidx) in recent_indices.iter().enumerate() {
            let Some(track) = app.library.tracks.get(tidx) else {
                continue;
            };
            let is_cur = cur_idx == Some(tidx);
            let title = track.title.clone();
            let artist = track.artist.clone();
            let album = track.album.clone();
            let art = track.artwork_path.clone();
            let dur = format_duration(track.duration_secs);
            let liked = track.liked;
            let tint = accent_color_for_index(tidx);
            let row_queue = recent_indices.clone();
            table = table.child(
                div()
                    .id(("home-recent-row", pos))
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(if is_cur { p.accent_dim } else { rgba(0x00000000) })
                    .hover(move |s| s.bg(if is_cur { p.accent_dim } else { p.surface2 }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.play_list(row_queue.clone(), pos, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.context_menu = Some(crate::app::TrackContextMenu {
                                track_idx: tidx,
                                row_pos: Some(pos),
                                x: f32::from(ev.position.x),
                                y: f32::from(ev.position.y),
                                confirm_delete: false,
                            });
                            cx.notify();
                        }),
                    )
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .w(px(26.0))
                            .flex()
                            .justify_end()
                            .child(if is_cur {
                                crate::icons::icon(crate::icons::PLAY, 12.0, p.accent)
                            } else {
                                div()
                                    .text_size(px(12.0))
                                    .text_color(p.muted2)
                                    .child(format!("{}", pos + 1))
                                    .into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(12.0))
                            .child(artwork_box(art.as_deref(), 36.0, 5.0, tint, p))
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
                                            .text_color(if is_cur { p.accent } else { p.text })
                                            .truncate()
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(p.muted)
                                            .truncate()
                                            .child(artist),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w(px(220.0))
                            .text_size(px(12.0))
                            .text_color(p.muted)
                            .truncate()
                            .child(album),
                    )
                    .child(
                        div()
                            .w(px(56.0))
                            .text_right()
                            .text_size(px(11.5))
                            .text_color(p.muted)
                            .child(dur),
                    )
                    .child(
                        div()
                            .id(("home-recent-like", pos))
                            .w(px(26.0))
                            .flex()
                            .justify_center()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_like(tidx, cx);
                                }),
                            )
                            .child(crate::icons::icon(
                                if liked {
                                    crate::icons::HEART_FILLED
                                } else {
                                    crate::icons::HEART
                                },
                                14.0,
                                if liked { p.accent } else { p.muted2 },
                            )),
                    ),
            );
        }

        content = content.child(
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
                        .child(section_label("RECENTLY ADDED", p))
                        .child(
                            div()
                                .id("home-recent-play-all")
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.accent)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.play_list(play_all_list.clone(), 0, cx);
                                }))
                                .child("Play All"),
                        ),
                )
                .child(table),
        );
    }

    if !app.library.mixes.is_empty() {
        content = content.child(render_mix_cards(app, p, cx));
    }

    let picks = made_for_you_picks(&app.library.mixes, app.library.tracks.len());
    if !picks.is_empty() {
        let queue: Vec<usize> = picks.iter().map(|(track_index, _)| *track_index).collect();
        let mut picks_row = div()
            .id("home-made-for-you-carousel")
            .flex()
            .flex_row()
            .gap(px(14.0))
            .overflow_x_scroll();
        for (position, (track_index, mix_title)) in picks.iter().enumerate() {
            let Some(track) = app.library.tracks.get(*track_index) else {
                continue;
            };
            let title = track.title.clone();
            let artist = track.artist.clone();
            let art = track.artwork_path.clone();
            let tint = accent_color_for_index(*track_index);
            let queue = queue.clone();
            let mix_title = mix_title.clone();
            picks_row = picks_row.child(
                div()
                    .id(("home-pick", position))
                    .w(px(212.0))
                    .flex_shrink_0()
                    .p(px(10.0))
                    .rounded(px(14.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.surface2).border_color(p.border2))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.play_list(queue.clone(), position, cx);
                    }))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(artwork_box(art.as_deref(), 190.0, 10.0, tint, p))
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
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(artist),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.accent)
                                    .truncate()
                                    .child(mix_title),
                            ),
                    ),
            );
        }

        content = content.child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(section_label("MADE FOR YOU", p))
                .child(picks_row),
        );
    }

    // ALBUMS SHELF
    if !app.library.albums.is_empty() {
        let mut albums_row = div()
            .id("home-albums-carousel")
            .flex()
            .flex_row()
            .gap(px(14.0))
            .overflow_x_scroll();
        for (alb_idx, alb) in app.library.albums.iter().take(10).enumerate() {
            let name = alb.name.clone();
            let artist = alb.artist.clone();
            let art = alb.artwork_path.clone();
            let quality = alb.best_quality;
            let tint = accent_color_for_index(alb_idx);
            albums_row = albums_row.child(
                div()
                    .id(("home-alb", alb_idx))
                    .w(px(176.0))
                    .p(px(10.0))
                    .rounded(px(14.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.surface2).border_color(p.border2))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate(NavPage::AlbumDetail(alb_idx), cx);
                    }))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(artwork_box(art.as_deref(), 154.0, 10.0, tint, p))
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
                                    .truncate()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(11.5))
                                            .text_color(p.muted)
                                            .truncate()
                                            .child(artist),
                                    )
                                    .child(quality_badge(quality, p)),
                            ),
                    ),
            );
        }

        content = content.child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(section_label("YOUR ALBUMS", p))
                        .child(
                            div()
                                .id("home-view-all-albums")
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.accent)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.navigate(NavPage::Albums, cx);
                                }))
                                .child("VIEW ALL →"),
                        ),
                )
                .child(albums_row),
        );
    }

    home_tab_transition(content.into_any_element(), HomeTab::Overview)
}

fn render_mix_cards(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let mut mixes_row = div().flex().flex_row().flex_wrap().gap(px(16.0));
    for (idx, mix) in app.library.mixes.iter().enumerate() {
        let indices = mix.track_indices.clone();
        let title = mix.title.clone();
        let subtitle = mix.subtitle.clone();
        let artworks = mix.collage_artworks.clone();
        let accent = mix.accent_rgb;

        mixes_row = mixes_row.child(
            div()
                .id(("mix-card", idx))
                .w(px(232.0))
                .p(px(12.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface2).border_color(p.border2))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.play_list(indices.clone(), 0, cx);
                }))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(mix_collage(&artworks, 206.0, accent, p))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(p.muted)
                                .truncate()
                                .child(subtitle),
                        ),
                ),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(section_label("YOUR MIXES", p))
        .child(mixes_row)
        .into_any_element()
}

fn made_for_you_picks(mixes: &[MixCard], track_count: usize) -> Vec<(usize, String)> {
    let mut seen = HashSet::new();
    let mut picks = Vec::new();

    for mix in mixes.iter().take(6) {
        let mut selected = 0;
        for &track_index in &mix.track_indices {
            if track_index >= track_count || !seen.insert(track_index) {
                continue;
            }
            picks.push((track_index, mix.title.clone()));
            selected += 1;
            if selected == 4 {
                break;
            }
        }
    }

    picks
}

#[cfg(test)]
mod home_tests {
    use super::*;
    use lokal_core::model::RgbColor;

    fn mix(id: &str, title: &str, track_indices: Vec<usize>) -> MixCard {
        MixCard {
            id: id.into(),
            title: title.into(),
            subtitle: String::new(),
            track_indices,
            collage_artworks: Vec::new(),
            accent_rgb: RgbColor {
                r: 232,
                g: 255,
                b: 87,
            },
        }
    }

    #[test]
    fn made_for_you_picks_skip_missing_and_duplicate_tracks_and_limit_each_mix() {
        let mixes = vec![
            mix("one", "First", vec![0, 1, 99, 2, 3, 4]),
            mix("two", "Second", vec![2, 3, 4, 5, 6, 7]),
        ];

        assert_eq!(
            made_for_you_picks(&mixes, 8),
            vec![
                (0, "First".into()),
                (1, "First".into()),
                (2, "First".into()),
                (3, "First".into()),
                (4, "Second".into()),
                (5, "Second".into()),
                (6, "Second".into()),
                (7, "Second".into()),
            ]
        );
    }

    #[test]
    fn made_for_you_picks_use_only_the_first_six_mixes() {
        let mixes = (0..7)
            .map(|index| {
                let start = index * 4;
                mix(
                    &format!("mix-{index}"),
                    &format!("Mix {index}"),
                    (start..start + 4).collect(),
                )
            })
            .collect::<Vec<_>>();

        let picks = made_for_you_picks(&mixes, 28);
        assert_eq!(picks.len(), 24);
        assert!(picks.iter().all(|(_, title)| title != "Mix 6"));
    }
}

fn home_seg_tab(label: &'static str, active: bool, p: ThemePalette) -> gpui::Div {
    div()
        .px(px(12.0))
        .py(px(4.5))
        .rounded(px(6.0))
        .bg(if active {
            p.accent
        } else {
            rgba(0x00000000)
        })
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if active { p.accent_fg } else { p.muted })
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s
            } else {
                s.text_color(p.text).bg(p.surface2)
            }
        })
        .child(label)
}

fn home_tab_transition(content: AnyElement, tab: HomeTab) -> AnyElement {
    let tab_id = match tab {
        HomeTab::Overview => "home-tab-content-local",
        HomeTab::Discovery => "home-tab-content-discovery",
        HomeTab::Flow => "home-tab-content-flow",
        HomeTab::Releases => "home-tab-content-releases",
        HomeTab::History => "home-tab-content-history",
    };
    div()
        .id(tab_id)
        .flex_1()
        .min_h_0()
        .child(content)
        .with_animation(
            "home-tab-transition",
            Animation::new(Duration::from_millis(180)).with_easing(|t| 1.0 - (1.0 - t).powi(3)),
            |element, progress| element.opacity(progress),
        )
        .into_any_element()
}

pub struct TrackListHero {
    pub artwork: Option<String>,
    pub badge: String,
    pub title: String,
    pub subtitle: String,
    pub tint: lokal_core::model::RgbColor,
    pub back_target: NavPage,
    pub back_label: &'static str,
}

pub fn render_track_list_page(
    app: &mut LokalApp,
    heading: String,
    subtitle: String,
    show_folder_bar: bool,
    hero: Option<TrackListHero>,
    _window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let p = app.palette();
    let count = app.filtered_tracks.len();
    let sort_label = app.sort_order.label();

    let mut root = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .px(px(28.0))
        .pt(px(20.0))
        .pb(px(96.0))
        .gap(px(14.0));

    if let Some(h) = hero {
        let back_page = h.back_target.clone();
        root = root.child(
            div()
                .w_full()
                .p(px(20.0))
                .rounded(px(18.0))
                .bg(mix_card_gradient(h.tint))
                .border_1()
                .border_color(rgba(0xffffff20))
                .flex()
                .flex_row()
                .items_end()
                .gap(px(20.0))
                .child(artwork_box(h.artwork.as_deref(), 132.0, 14.0, h.tint, p))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .id("hero-back-btn")
                                        .px(px(10.0))
                                        .py(px(3.0))
                                        .rounded(px(999.0))
                                        .bg(rgba(0x00000044))
                                        .text_size(px(11.0))
                                        .text_color(gpui::rgb(0xffffff))
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.navigate(back_page.clone(), cx);
                                        }))
                                        .child(h.back_label),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgba(0xffffffbb))
                                        .child(h.badge),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(gpui::rgb(0xffffff))
                                .truncate()
                                .child(h.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(rgba(0xffffffcc))
                                .child(h.subtitle.clone()),
                        )
                        .child(
                            div()
                                .pt(px(6.0))
                                .flex()
                                .flex_row()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .id("hero-play-btn")
                                        .px(px(18.0))
                                        .py(px(8.0))
                                        .rounded(px(999.0))
                                        .bg(p.accent)
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.accent_fg)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let list = this.filtered_tracks.clone();
                                            this.play_list(list, 0, cx);
                                        }))
                                        .child("▶ Play"),
                                )
                                .child(
                                    div()
                                        .id("hero-shuffle-btn")
                                        .px(px(16.0))
                                        .py(px(8.0))
                                        .rounded(px(999.0))
                                        .bg(rgba(0xffffff1e))
                                        .border_1()
                                        .border_color(rgba(0xffffff2e))
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(gpui::rgb(0xffffff))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let list = this.filtered_tracks.clone();
                                            this.queue.shuffle = true;
                                            this.play_list(list, 0, cx);
                                        }))
                                        .child("⇄ Shuffle"),
                                )
                                .when(matches!(app.page, NavPage::ArtistDetail(_)), |d| {
                                    let artist_name = h.title.clone();
                                    let is_followed = app.settings.followed_artists.iter().any(|a| a.eq_ignore_ascii_case(&artist_name));
                                    let a_follow = artist_name.clone();
                                    let a_online = artist_name.clone();
                                    d.child(
                                        div()
                                            .id("hero-follow-btn")
                                            .px(px(14.0))
                                            .py(px(8.0))
                                            .rounded(px(999.0))
                                            .bg(if is_followed { p.accent_dim } else { rgba(0xffffff1e) })
                                            .border_1()
                                            .border_color(if is_followed { p.accent } else { rgba(0xffffff2e) })
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if is_followed { p.accent } else { gpui::rgb(0xffffff) })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.toggle_follow_artist(&a_follow, cx);
                                            }))
                                            .child(if is_followed { "✓ Following" } else { "+ Follow" }),
                                    )
                                    .child(
                                        div()
                                            .id("hero-artist-online-btn")
                                            .px(px(14.0))
                                            .py(px(8.0))
                                            .rounded(px(999.0))
                                            .bg(rgba(0xffffff1e))
                                            .border_1()
                                            .border_color(rgba(0xffffff2e))
                                            .text_size(px(12.0))
                                            .text_color(gpui::rgb(0xffffff))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.lookup_online_artist(a_online.clone(), cx);
                                            }))
                                            .child(if app.catalogue_loading { "Loading…" } else { "Online Discography" }),
                                    )
                                })
                                .when(matches!(app.page, NavPage::AlbumDetail(_)), |d| {
                                    let alb_title = h.title.clone();
                                    let alb_artist = h.subtitle.split(" · ").next().unwrap_or("").to_string();
                                    d.child(
                                        div()
                                            .id("hero-album-online-btn")
                                            .px(px(14.0))
                                            .py(px(8.0))
                                            .rounded(px(999.0))
                                            .bg(rgba(0xffffff1e))
                                            .border_1()
                                            .border_color(rgba(0xffffff2e))
                                            .text_size(px(12.0))
                                            .text_color(gpui::rgb(0xffffff))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.lookup_online_album(alb_title.clone(), alb_artist.clone(), cx);
                                            }))
                                            .child(if app.catalogue_loading { "Loading…" } else { "Online Info" }),
                                    )
                                }),
                        ),
                ),
        );
    } else {
        // Top Header + Filter Pills + Sort
        let mut filters = div().flex().flex_row().items_center().gap(px(6.0)).flex_wrap();
        for qf in QualityFilter::ALL {
            let active = app.quality_filter == qf;
            filters = filters.child(
                pill_button(qf.label(), active, p)
                    .id(("qf", qf as usize))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_quality_filter(qf, cx);
                    })),
            );
        }
        filters = filters.child(
            div()
                .id("sort-cycle-btn")
                .px(px(12.0))
                .py(px(5.0))
                .rounded(px(999.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.border)
                .text_size(px(12.0))
                .text_color(p.text)
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface3))
                .on_click(cx.listener(|this, _, _, cx| this.cycle_sort(cx)))
                .child(format!("Sort: {sort_label} ▾")),
        );

        root = root.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(22.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child(heading),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(p.muted)
                                .child(subtitle),
                        ),
                )
                .child(filters),
        );
    }

    // Music folder bar (just like library.webp!)
    if show_folder_bar {
        let folder_summary = if app.music_folders.is_empty() {
            "No music folder configured yet".to_string()
        } else {
            app.music_folders
                .iter()
                .map(|pb| pb.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("  ·  ")
        };
        let scan_label = if let Some(ref prog) = app.scan_progress {
            let found = prog.files_found.load(Ordering::Relaxed);
            let done = prog.files_scanned.load(Ordering::Relaxed)
                + prog.files_skipped.load(Ordering::Relaxed);
            format!("Scanning {done}/{found}…")
        } else {
            "↻ Rescan".to_string()
        };

        root = root.child(
            div()
                .w_full()
                .px(px(16.0))
                .py(px(12.0))
                .rounded(px(12.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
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
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child("Music Folder"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(p.muted)
                                .truncate()
                                .child(folder_summary),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("lib-rescan-btn")
                                .px(px(12.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(p.border)
                                .text_size(px(12.0))
                                .text_color(p.text)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface3))
                                .on_click(cx.listener(|this, _, _, cx| this.start_background_scan(cx)))
                                .child(scan_label),
                        )
                        .child(
                            div()
                                .id("lib-add-folder-btn")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.pick_and_scan_folder(cx)))
                                .child("Add Folder"),
                        ),
                ),
        );
    }

    if count == 0 {
        if app.library.tracks.is_empty() {
            root = root.child(render_empty_onboarding(app, p, cx));
        } else {
            root = root.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.0))
                    .text_color(p.muted)
                    .child("No tracks match the current filter/search."),
            );
        }
        return root.into_any_element();
    }

    // Online Artist / Album catalogue enrichment panel
    if let Some(ref page) = app.online_artist_page {
        use crate::app::ArtistReleaseFilter;
        let mut filter_bar = div().flex().flex_row().gap(px(6.0));
        for (lbl, rf) in [
            ("All", ArtistReleaseFilter::All),
            ("Albums", ArtistReleaseFilter::Albums),
            ("Singles / EPs", ArtistReleaseFilter::SinglesEps),
        ] {
            filter_bar = filter_bar.child(
                pill_button(lbl, app.artist_release_filter == rf, p)
                    .id(("art-rf", rf as usize))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.artist_release_filter = rf;
                        cx.notify();
                    })),
            );
        }
        let mut rel_row = div().flex().flex_row().flex_wrap().gap(px(8.0));
        for alb in page.albums.iter().filter(|a| match app.artist_release_filter {
            ArtistReleaseFilter::All => true,
            ArtistReleaseFilter::Albums => a.kind == "album",
            ArtistReleaseFilter::SinglesEps => a.kind == "single" || a.kind == "ep",
        }).take(10) {
            rel_row = rel_row.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(9.0))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(11.5))
                    .text_color(p.text)
                    .child(format!("{} ({})", alb.title, alb.year.map(|y| y.to_string()).unwrap_or_else(|| alb.kind.clone()))),
            );
        }
        root = root.child(
            div()
                .p(px(14.0))
                .rounded(px(12.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.accent)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when_some(page.biography.clone(), |d, bio| {
                    d.child(div().text_size(px(12.0)).text_color(p.muted).child(bio))
                })
                .child(filter_bar)
                .child(rel_row),
        );
    }
    if let Some(ref alb) = app.online_album_page {
        root = root.child(
            div()
                .p(px(14.0))
                .rounded(px(12.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.accent)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child(format!(
                            "Online Catalogue: {} — {} ({} tracks{})",
                            alb.title,
                            alb.artist,
                            alb.tracks.len(),
                            alb.genre.as_deref().map(|g| format!(" · {g}")).unwrap_or_default()
                        )),
                )
                .when_some(alb.copyright.clone(), |d, c| {
                    d.child(div().text_size(px(11.0)).text_color(p.muted).child(c))
                }),
        );
    }

    // Floating Multi-Select SelectionBar
    if !app.selected_track_indices.is_empty() {
        let sel_n = app.selected_track_indices.len();
        let mut bar = div()
            .px(px(14.0))
            .py(px(8.0))
            .rounded(px(12.0))
            .bg(p.accent_dim)
            .border_1()
            .border_color(p.accent)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.accent)
                    .child(format!("{sel_n} track(s) selected")),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(pill_button("Play Next", false, p).id("sel-next").on_click(cx.listener(|this, _, _, cx| this.selection_queue_next(cx))))
                    .child(pill_button("+ Queue", false, p).id("sel-queue").on_click(cx.listener(|this, _, _, cx| this.selection_queue_append(cx))))
                    .child(pill_button("+ Playlist", false, p).id("sel-pl").on_click(cx.listener(|this, _, _, cx| {
                        this.show_selection_playlist_picker = !this.show_selection_playlist_picker;
                        cx.notify();
                    })))
                    .child(pill_button("Clear", false, p).id("sel-clear").on_click(cx.listener(|this, _, _, cx| {
                        this.selected_track_indices.clear();
                        this.show_selection_playlist_picker = false;
                        cx.notify();
                    }))),
            );
        if app.show_selection_playlist_picker && !app.playlists.is_empty() {
            let mut pl_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
            for (pi, pl) in app.playlists.iter().enumerate() {
                let pid = pl.id.clone();
                pl_row = pl_row.child(
                    pill_button(pl.name.clone(), false, p)
                        .id(("sel-pl-pick", pi))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selection_add_to_playlist(&pid, cx);
                        })),
                );
            }
            bar = div().flex().flex_col().gap(px(6.0)).child(bar).child(pl_row);
        }
        root = root.child(bar);
    }

    // Library Folders Browser Toggle
    if show_folder_bar {
        root = root.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(pill_button("Tracks View", !app.library_folders_mode, p).id("lib-view-tracks").on_click(cx.listener(|this, _, _, cx| {
                    this.library_folders_mode = false;
                    cx.notify();
                })))
                .child(pill_button("Folders Browser", app.library_folders_mode, p).id("lib-view-folders").on_click(cx.listener(|this, _, _, cx| {
                    this.library_folders_mode = true;
                    cx.notify();
                })))
                .when(app.library_folders_mode && !app.library_folder_prefix.is_empty(), |d| {
                    d.child(pill_button("↑ All Folders", false, p).id("lib-folder-up").on_click(cx.listener(|this, _, _, cx| {
                        this.library_folder_prefix.clear();
                        cx.notify();
                    })))
                }),
        );
        if app.library_folders_mode {
            let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
            for t in &app.library.tracks {
                let parent = std::path::Path::new(&t.file_path)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Unknown".into());
                *counts.entry(parent).or_insert(0) += 1;
            }
            let mut fcol = div().id("lib-folders-scroll").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(6.0));
            for (fi, (folder, n)) in counts.into_iter().enumerate() {
                let f_sel = folder.clone();
                fcol = fcol.child(
                    div()
                        .id(("lib-folder-row", fi))
                        .px(px(14.0))
                        .py(px(9.0))
                        .rounded(px(10.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .hover(move |s| s.bg(p.surface2).border_color(p.accent))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.library_folder_prefix = f_sel.clone();
                            this.library_folders_mode = false;
                            this.search_query = std::path::Path::new(&f_sel)
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            this.recompute_filtered_tracks();
                            cx.notify();
                        }))
                        .flex()
                        .flex_row()
                        .justify_between()
                        .child(div().text_size(px(12.5)).text_color(p.text).truncate().child(format!("📁 {folder}")))
                        .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child(format!("{n} track(s)"))),
                );
            }
            root = root.child(fcol);
            return root.into_any_element();
        }
    }

    // Track count + PLAY ALL + Playlist Export/Delete bar
    let active_pl_id = match &app.page {
        NavPage::Playlist(id) => Some(id.clone()),
        _ => None,
    };
    let confirming_delete = active_pl_id
        .as_deref()
        .zip(app.confirm_delete_playlist_id.as_deref())
        .map(|(a, b)| a == b)
        .unwrap_or(false);
    let mut action_bar = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .child(
            div()
                .id("export-m3u-list")
                .text_size(px(11.5))
                .text_color(p.muted)
                .hover(move |s| s.text_color(p.text))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.export_active_playlist_m3u8(cx)))
                .child("↑ Export M3U8"),
        );

    if active_pl_id.is_some() {
        action_bar = action_bar.child(
            div()
                .id("delete-pl-btn")
                .px(px(if confirming_delete { 9.0 } else { 0.0 }))
                .py(px(if confirming_delete { 3.0 } else { 0.0 }))
                .rounded(px(6.0))
                .bg(if confirming_delete {
                    p.red
                } else {
                    rgba(0x00000000)
                })
                .text_size(px(11.5))
                .font_weight(if confirming_delete {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if confirming_delete {
                    gpui::rgb(0xffffff)
                } else {
                    p.red
                })
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.request_or_confirm_delete_playlist(cx)))
                .child(if confirming_delete {
                    "Confirm Delete?"
                } else {
                    "Delete Playlist"
                }),
        );
        if confirming_delete {
            action_bar = action_bar.child(
                div()
                    .id("cancel-delete-pl-btn")
                    .text_size(px(11.5))
                    .text_color(p.muted)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_delete_playlist_id = None;
                        cx.notify();
                    }))
                    .child("Cancel"),
            );
        }
    }

    action_bar = action_bar.child(
        div()
            .id("play-all-list")
            .text_size(px(11.5))
            .font_weight(FontWeight::BOLD)
            .text_color(p.accent)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                let list = this.filtered_tracks.clone();
                this.play_list(list, 0, cx);
            }))
            .child("▶ PLAY ALL"),
    );

    root = root.child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(p.muted)
                    .child(format!("{count} tracks")),
            )
            .child(action_bar),
    );

    // Column Headers
    root = root.child(
        div()
            .w_full()
            .px(px(10.0))
            .pb(px(6.0))
            .border_b_1()
            .border_color(p.border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.muted2)
            .child(div().w(px(34.0)).child("#"))
            .child(div().flex_1().min_w_0().child("TITLE"))
            .child(div().w(px(190.0)).child("ALBUM"))
            .child(div().w(px(114.0)).child("FORMAT"))
            .child(div().w(px(86.0)).child("QUALITY"))
            .child(div().w(px(54.0)).text_right().child("TIME"))
            .child(div().w(px(96.0))),
    );

    let view_entity = cx.entity().clone();
    let list_el = uniform_list("library-uniform-list", count, move |range, _window, cx| {
        let app_ref = view_entity.read(cx);
        let p = app_ref.palette();
        let current_idx = app_ref.current_track_index;
        let is_playing = app_ref.snapshot.status == PlaybackStatus::Playing;
        let in_user_pl = matches!(app_ref.page, NavPage::Playlist(_));
        let compact = app_ref.settings.compact_density;
        let row_h = if compact { 44.0 } else { 54.0 };
        let art_sz = if compact { 32.0 } else { 38.0 };
        let mut rows = Vec::with_capacity(range.len());

        for row_pos in range {
            let Some(&track_idx) = app_ref.filtered_tracks.get(row_pos) else {
                continue;
            };
            let Some(track) = app_ref.library.tracks.get(track_idx) else {
                continue;
            };
            let is_current = current_idx == Some(track_idx);
            let is_selected = app_ref.selected_track_indices.contains(&track_idx);
            let track_id = track.id.clone();
            let title = track.title.clone();
            let artist = track.artist.clone();
            let album = track.album.clone();
            let art = track.artwork_path.clone();
            let fmt_str = track.format_summary();
            let tier = track.quality_tier;
            let dur_str = format_duration(track.duration_secs);
            let liked = track.liked;
            let tint = accent_color_for_index(track_idx);

            let ent_play = view_entity.clone();
            let ent_like = view_entity.clone();
            let ent_q = view_entity.clone();
            let ent_rm = view_entity.clone();
            let ent_ctx_r = view_entity.clone();
            let ent_ctx_btn = view_entity.clone();

            let mut row = div()
                .id(("track-row", row_pos))
                .h(px(row_h))
                .w_full()
                .px(px(10.0))
                .rounded(px(9.0))
                .bg(if is_current || is_selected { p.accent_dim } else { rgba(0x00000000) })
                .hover(move |s| s.bg(if is_current || is_selected { p.accent_dim } else { p.surface2 }))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Right, move |ev: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let pos = ev.position;
                    ent_ctx_r.update(cx, |this, cx| {
                        this.open_context_menu(track_idx, Some(row_pos), pos, cx);
                    });
                })
                .on_click(move |ev: &gpui::ClickEvent, _, cx| {
                    let mods = ev.modifiers();
                    ent_play.update(cx, |this, cx| {
                        this.handle_track_row_click(
                            row_pos,
                            track_idx,
                            mods.control || mods.platform,
                            mods.shift,
                            cx,
                        );
                    });
                })
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .w(px(34.0))
                        .text_size(px(12.0))
                        .font_weight(if is_current {
                            FontWeight::BOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if is_current { p.accent } else { p.muted })
                        .child(if is_current && is_playing {
                            "▶".to_string()
                        } else {
                            format!("{}", row_pos + 1)
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(artwork_box(art.as_deref(), art_sz, 6.0, tint, p))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if is_current { p.accent } else { p.text })
                                        .truncate()
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(p.muted)
                                        .truncate()
                                        .child(artist),
                                ),
                        ),
                )
                .child(
                    div()
                        .w(px(190.0))
                        .text_size(px(12.5))
                        .text_color(p.muted)
                        .truncate()
                        .child(album),
                )
                .child(
                    div()
                        .w(px(114.0))
                        .text_size(px(11.0))
                        .text_color(p.muted2)
                        .truncate()
                        .child(fmt_str),
                )
                .child(div().w(px(86.0)).flex().items_center().child(quality_badge(tier, p)))
                .child(
                    div()
                        .w(px(54.0))
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .text_right()
                        .child(dur_str),
                )
                .child(
                    div()
                        .id(("qnext-btn", row_pos))
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted2)
                        .hover(move |s| s.bg(p.surface3).text_color(p.accent))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            ent_q.update(cx, |this, cx| {
                                this.queue_play_next(track_idx, cx);
                            });
                        })
                        .child("+Q"),
                )
                .child(
                    div()
                        .id(("like-btn", row_pos))
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(14.0))
                        .text_color(if liked { p.accent } else { p.muted2 })
                        .hover(move |s| s.text_color(p.accent))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            ent_like.update(cx, |this, cx| {
                                this.toggle_like(track_idx, cx);
                            });
                        })
                        .child(if liked { "♥" } else { "♡" }),
                )
                .child(
                    div()
                        .id(("more-btn", row_pos))
                        .w(px(24.0))
                        .h(px(28.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(14.0))
                        .text_color(p.muted2)
                        .hover(move |s| s.bg(p.surface3).text_color(p.text))
                        .on_mouse_down(MouseButton::Left, move |ev: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let pos = ev.position;
                            ent_ctx_btn.update(cx, |this, cx| {
                                this.open_context_menu(track_idx, Some(row_pos), pos, cx);
                            });
                        })
                        .child("⋯"),
                );

            if in_user_pl {
                row = row.child(
                    div()
                        .id(("rm-pl-btn", row_pos))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(p.muted2)
                        .hover(move |s| s.text_color(p.red))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            let tid = track_id.clone();
                            ent_rm.update(cx, |this, cx| {
                                this.remove_track_from_active_playlist(&tid, cx);
                            });
                        })
                        .child("✕"),
                );
            }
            rows.push(row);
        }
        rows
    })
    .flex_1()
    .w_full()
    .track_scroll(&app.library_scroll);

    root = root.child(list_el);
    root.into_any_element()
}

pub fn render_albums(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.palette();
    let mut grid = div().flex().flex_row().flex_wrap().gap(px(16.0));
    let q = app.search_query.to_ascii_lowercase();

    for (idx, alb) in app.library.albums.iter().enumerate() {
        if !q.is_empty()
            && !alb.name.to_ascii_lowercase().contains(&q)
            && !alb.artist.to_ascii_lowercase().contains(&q)
        {
            continue;
        }
        let name = alb.name.clone();
        let artist = alb.artist.clone();
        let art = alb.artwork_path.clone();
        let tracks_n = alb.track_indices.len();
        let tier = alb.best_quality;
        let tint = accent_color_for_index(idx);

        grid = grid.child(
            div()
                .id(("alb-card", idx))
                .w(px(192.0))
                .p(px(12.0))
                .rounded(px(15.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface2).border_color(p.border2))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(NavPage::AlbumDetail(idx), cx);
                }))
                .flex()
                .flex_col()
                .gap(px(9.0))
                .child(artwork_box(art.as_deref(), 166.0, 10.0, tint, p))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .truncate()
                                .child(name),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(p.muted)
                                .truncate()
                                .child(format!("{artist} · {tracks_n} tracks")),
                        )
                        .child(div().pt(px(2.0)).flex().child(quality_badge(tier, p))),
                ),
        );
    }

    div()
        .id("albums-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(28.0))
        .py(px(22.0))
        .pb(px(116.0))
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(
            div()
                .text_size(px(24.0))
                .font_weight(FontWeight::BOLD)
                .text_color(p.text)
                .child(format!("Albums ({})", app.library.albums.len())),
        )
        .child(grid)
        .into_any_element()
}

pub fn render_artists(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.palette();
    let mut grid = div().flex().flex_row().flex_wrap().gap(px(16.0));
    let q = app.search_query.to_ascii_lowercase();

    for (idx, art) in app.library.artists.iter().enumerate() {
        if !q.is_empty() && !art.name.to_ascii_lowercase().contains(&q) {
            continue;
        }
        let name = art.name.clone();
        let cover = art.artwork_path.clone();
        let meta = format!("{} albums · {} tracks", art.album_count, art.track_indices.len());
        let tint = accent_color_for_index(idx + 2);

        grid = grid.child(
            div()
                .id(("artist-card", idx))
                .w(px(186.0))
                .p(px(14.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .cursor_pointer()
                .hover(move |s| s.bg(p.surface2).border_color(p.border2))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(NavPage::ArtistDetail(idx), cx);
                }))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.0))
                .child(artwork_box(cover.as_deref(), 132.0, 999.0, tint, p))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .truncate()
                                .child(name),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(p.muted)
                                .child(meta),
                        ),
                ),
        );
    }

    div()
        .id("artists-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(28.0))
        .py(px(22.0))
        .pb(px(116.0))
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(
            div()
                .text_size(px(24.0))
                .font_weight(FontWeight::BOLD)
                .text_color(p.text)
                .child(format!("Artists ({})", app.library.artists.len())),
        )
        .child(grid)
        .into_any_element()
}

pub fn render_quality_audit(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.palette();
    let s = app.library.stats.clone();
    let total = s.total_tracks.max(1);

    let tiers: [(QualityTier, QualityFilter, usize, &str); 5] = [
        (QualityTier::HiRes, QualityFilter::HiRes, s.hires_count + s.atmos_count, "24-bit or >48 kHz lossless / Atmos"),
        (QualityTier::Lossless, QualityFilter::Lossless, s.lossless_count, "16-bit / 44.1–48 kHz CD lossless"),
        (QualityTier::High, QualityFilter::High, s.high_count, "MP3/AAC ≥256 kbps or Opus ≥160 kbps"),
        (QualityTier::Low, QualityFilter::Low, s.low_count, "Lossy below high threshold"),
        (QualityTier::Suspect, QualityFilter::Suspect, s.suspect_count, "Flagged potential upscaled lossless"),
    ];

    let mut cards = div().flex().flex_row().flex_wrap().gap(px(14.0));
    for (idx, (tier, qf, count, desc)) in tiers.iter().enumerate() {
        let pct = (*count * 100) / total;
        let (_bg, _border, fg) = p.quality_colors(*tier);
        let qf_copy = *qf;
        cards = cards.child(
            div()
                .id(("qa-tier", idx))
                .w(px(240.0))
                .p(px(18.0))
                .rounded(px(14.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .cursor_pointer()
                .hover(move |st| st.bg(p.surface2).border_color(p.border2))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.quality_filter = qf_copy;
                    this.navigate(NavPage::Library, cx);
                }))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(quality_badge(*tier, p))
                        .child(div().text_size(px(12.0)).text_color(p.muted).child(format!("{pct}%"))),
                )
                .child(
                    div()
                        .text_size(px(28.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(fg)
                        .child(format!("{count}")),
                )
                .child(div().text_size(px(11.5)).text_color(p.muted).child(*desc)),
        );
    }

    let spectral_btn_label = if let Some(ref prog) = app.spectral_progress {
        let done = prog.checked.load(Ordering::Relaxed);
        let tot = prog.total.load(Ordering::Relaxed);
        let sus = prog.suspect.load(Ordering::Relaxed);
        format!("Auditing {done}/{tot} ({sus} suspect)…")
    } else {
        "◈ Run Pure-Rust Spectral Fake-FLAC Audit".to_string()
    };

    div()
        .id("quality-scroll")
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
                                .child("Audio Quality"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child("Pure-Rust Symphonia + FFT spectral cutoff checker (zero ffmpeg) — click any tier to inspect."),
                        ),
                )
                .child(
                    div()
                        .id("run-spectral-audit-btn")
                        .px(px(16.0))
                        .py(px(9.0))
                        .rounded(px(10.0))
                        .bg(p.accent)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent_fg)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.start_spectral_audit(cx)))
                        .child(spectral_btn_label),
                ),
        )
        .child(cards)
        .into_any_element()
}

pub fn render_engine_eq(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.palette();
    let pipe = app.snapshot.pipeline.clone();

    // 10-Band Interactive Graphic EQ
    let mut eq_sliders = div()
        .flex()
        .flex_row()
        .items_end()
        .justify_between()
        .gap(px(10.0))
        .pt(px(12.0));

    for band in 0..10 {
        let db = app.eq_gains[band];
        let norm = ((db + 12.0) / 24.0).clamp(0.0, 1.0);
        let fill_h = (norm * 140.0).max(4.0);
        let slot = app.eq_band_bounds[band].clone();

        eq_sliders = eq_sliders.child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(if app.eq_enabled && db.abs() > 0.1 {
                            p.accent
                        } else {
                            p.muted
                        })
                        .child(format!("{:+.1}", db)),
                )
                .child(
                    div()
                        .id(("eq-band", band))
                        .relative()
                        .w(px(28.0))
                        .h(px(140.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.dragging_eq_band = Some(band);
                                this.eq_band_from_click(band, ev.position.y, cx);
                            }),
                        )
                        .flex()
                        .flex_col()
                        .justify_end()
                        .overflow_hidden()
                        .child(
                            div()
                                .w_full()
                                .h(px(fill_h))
                                .bg(if app.eq_enabled { p.accent } else { p.muted2 })
                                .rounded_b(px(7.0)),
                        )
                        .child(bounds_tracker(slot)),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.muted)
                        .child(EQ_LABELS[band]),
                ),
        );
    }

    let mut preset_bar = div().flex().flex_row().gap(px(6.0)).flex_wrap();
    for preset in EqPreset::ALL {
        let active = app.eq_preset == Some(preset);
        preset_bar = preset_bar.child(
            pill_button(preset.name(), active, p)
                .id(("eq-preset", preset as usize))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.apply_eq_preset(preset, cx);
                })),
        );
    }

    // Output Devices List
    let selected_dev = app.audio.selected_device().map(|s| s.to_string());
    let mut devices_col = div().flex().flex_col().gap(px(6.0));
    for (idx, dev) in app.output_devices.iter().enumerate() {
        let is_selected = match &selected_dev {
            Some(sel) => sel == &dev.name,
            None => dev.is_default,
        };
        let dev_name = dev.name.clone();
        let dev_name_click = dev.name.clone();
        devices_col = devices_col.child(
            div()
                .id(("dev-row", idx))
                .px(px(12.0))
                .py(px(9.0))
                .rounded(px(10.0))
                .bg(if is_selected { p.accent_dim } else { p.surface2 })
                .border_1()
                .border_color(if is_selected { p.accent } else { p.border })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_output_device(Some(dev_name_click.clone()), cx);
                }))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(if is_selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .text_color(if is_selected { p.accent } else { p.text })
                        .child(dev_name),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(p.muted)
                        .child(if dev.is_default { "Default" } else { "Device" }),
                ),
        );
    }

    div()
        .id("engine-scroll")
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
                                .text_size(px(26.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("Rust Audio Engine & Equalizer"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child("Symphonia 0.6 · CPAL 0.18 · Lock-Free Ringbuf · 10-Band Biquad DSP · Live FFT"),
                        ),
                )
                .child(
                    div()
                        .id("eq-master-toggle")
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded(px(999.0))
                        .bg(if app.eq_enabled { p.accent } else { p.surface2 })
                        .border_1()
                        .border_color(if app.eq_enabled { p.accent } else { p.border })
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if app.eq_enabled { p.accent_fg } else { p.text })
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_eq(cx)))
                        .child(if app.eq_enabled { "EQ: ON" } else { "EQ: BYPASSED" }),
                ),
        )
        // Signal Path Banner
        .child(
            div()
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
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(section_label("LIVE SIGNAL PATH", p))
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(3.0))
                                .rounded(px(999.0))
                                .bg(p.accent_dim)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent)
                                .child(pipe.path_verdict()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .flex_wrap()
                        .child(pipe_node(
                            "SOURCE",
                            format!(
                                "{} · {} Hz{}",
                                pipe.source_codec,
                                pipe.source_sample_rate,
                                pipe.source_bit_depth
                                    .map(|b| format!(" · {b}-bit"))
                                    .unwrap_or_default()
                            ),
                            p,
                        ))
                        .child(div().text_color(p.muted2).child("→"))
                        .child(pipe_node(
                            "DSP / EQ",
                            if pipe.eq_active {
                                "10-Band Biquad Active".to_string()
                            } else {
                                "Bypassed (Unity)".to_string()
                            },
                            p,
                        ))
                        .child(div().text_color(p.muted2).child("→"))
                        .child(pipe_node(
                            "RING BUFFER",
                            format!("{}% filled · SPSC lock-free", pipe.buffer_fill_pct),
                            p,
                        ))
                        .child(div().text_color(p.muted2).child("→"))
                        .child(pipe_node(
                            "OUTPUT",
                            format!("{} · {} Hz", pipe.device_name, pipe.output_sample_rate),
                            p,
                        )),
                ),
        )
        // 10-Band EQ Panel + Large Spectrum
        .child(
            div()
                .p(px(18.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(section_label("10-BAND GRAPHIC EQUALIZER (CLICK BARS TO ADJUST ±12 dB)", p))
                        .child(preset_bar),
                )
                .child(eq_sliders),
        )
        // Enlarged 32-Band FFT Spectrum
        .child(
            div()
                .p(px(18.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(section_label("REAL-TIME 32-BAND FFT SPECTRUM", p))
                .child(
                    div()
                        .h(px(110.0))
                        .flex()
                        .items_end()
                        .justify_center()
                        .child(spectrum_bars(&app.snapshot.spectrum, p.accent, 10.0, 96.0, 4.0)),
                ),
        )
        // Output Devices
        .child(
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
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(section_label("AUDIO OUTPUT DEVICES (CPAL)", p))
                        .child(
                            div()
                                .id("engine-refresh-devices")
                                .px(px(11.0))
                                .py(px(4.0))
                                .rounded(px(8.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(p.border)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface3))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.refresh_output_devices(cx);
                                }))
                                .child("↻ Refresh Devices"),
                        ),
                )
                .child(devices_col),
        )
        .into_any_element()
}

fn render_empty_onboarding(
    _app: &mut LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    div()
        .w_full()
        .p(px(32.0))
        .rounded(px(20.0))
        .bg(mix_card_gradient(lokal_core::model::RgbColor {
            r: 42,
            g: 36,
            b: 72,
        }))
        .border_1()
        .border_color(rgba(0xffffff22))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(14.0))
        .child(
            div()
                .px(px(10.0))
                .py(px(3.0))
                .rounded(px(999.0))
                .bg(p.accent)
                .text_size(px(10.5))
                .font_weight(FontWeight::BOLD)
                .text_color(p.accent_fg)
                .child(format!("LOKAL RUST {}", env!("CARGO_PKG_VERSION"))),
        )
        .child(
            div()
                .text_size(px(24.0))
                .font_weight(FontWeight::BOLD)
                .text_color(gpui::rgb(0xffffff))
                .child("Point Lokal at your music library — or audition the native engine right now."),
        )
        .child(
            div()
                .text_size(px(13.5))
                .text_color(rgba(0xffffffcc))
                .child("Lokal automatically imports your existing Electron lokal.db when present, or scans FLAC, WAV, ALAC, MP3, Opus, and OGG in parallel across all CPU cores."),
        )
        .child(
            div()
                .pt(px(6.0))
                .flex()
                .flex_row()
                .gap(px(12.0))
                .child(
                    div()
                        .id("onboard-pick-folder")
                        .px(px(18.0))
                        .py(px(10.0))
                        .rounded(px(10.0))
                        .bg(p.accent)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent_fg)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.pick_and_scan_folder(cx)))
                        .child("Select Music Folder"),
                ),
        )
        .into_any_element()
}

fn section_label(text: &'static str, p: ThemePalette) -> AnyElement {
    div()
        .text_size(px(11.0))
        .font_weight(FontWeight::BOLD)
        .text_color(p.muted)
        .child(text)
        .into_any_element()
}

fn pipe_node(label: &'static str, value: String, p: ThemePalette) -> AnyElement {
    div()
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .bg(p.surface2)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(9.5))
                .font_weight(FontWeight::BOLD)
                .text_color(p.muted2)
                .child(label),
        )
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text)
                .child(value),
        )
        .into_any_element()
}

#[allow(dead_code)]
fn _unused_color(_: gpui::Hsla) {
    let _ = rgb_with_alpha(lokal_core::model::RgbColor::DEFAULT_ACCENT, 0.5);
}
