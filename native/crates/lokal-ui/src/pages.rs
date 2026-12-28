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
    let floating_bar = app.settings.player_bar_surface != "off";

    let mut content = div()
        .id("home-scroll")
        .track_scroll(&app.home_scroll)
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            if this.home_smooth.handle_wheel(ev, &this.home_scroll, window) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .w_full()
        .h_full()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(32.0))
        .py(px(16.0))
        .pb(px(if floating_bar { 104.0 } else { 32.0 }))
        .flex()
        .flex_col()
        .gap(px(24.0));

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
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child(msg.headline),
                )
                .child(
                    div()
                        .text_size(px(13.0))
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
                .p(px(4.0))
                .rounded(px(8.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
            .child(
                home_seg_tab("LOCAL", app.home_tab == HomeTab::Overview, p)
                    .id("home-tab-local")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeTab::Overview;
                        this.home_smooth.reset(&this.home_scroll);
                        this.page_fade_anim = 0.0;
                        cx.notify();
                    })),
            )
            .child(
                home_seg_tab("DISCOVERY", app.home_tab == HomeTab::Discovery, p)
                    .id("home-tab-discovery")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeTab::Discovery;
                        this.home_smooth.reset(&this.home_scroll);
                        this.page_fade_anim = 0.0;
                        cx.notify();
                    })),
            )
            .child(
                home_seg_tab("FLOW", app.home_tab == HomeTab::Flow, p)
                    .id("home-tab-flow")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeTab::Flow;
                        this.home_smooth.reset(&this.home_scroll);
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
                        this.home_smooth.reset(&this.home_scroll);
                        this.page_fade_anim = 0.0;
                        cx.notify();
                    })),
            )
            .child(
                home_seg_tab("HISTORY", app.home_tab == HomeTab::History, p)
                    .id("home-tab-history")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeTab::History;
                        this.home_smooth.reset(&this.home_scroll);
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
        let mut prov_bar = div().flex().flex_row().items_center().gap(px(8.0)).flex_wrap();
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
                .py(px(4.0))
                .rounded(px(999.0))
                .bg(p.accent)
                .text_size(px(12.0))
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
                        .child(div().text_size(px(13.0)).text_color(p.text).child(err.clone()))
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
                            .p(px(16.0))
                            .rounded(px(16.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(div().text_size(px(13.0)).font_weight(FontWeight::BOLD).text_color(p.text).truncate().child(shelf.title.clone()))
                            .child(div().text_size(px(11.0)).text_color(p.muted).child(shelf.subtitle.clone())),
                    );
                }
                content = content.child(section_label("MIXES & SHELVES", p)).child(shelf_row);
            }
            if !feed.quick_picks.is_empty() {
                let mut picks_col = div().flex().flex_col().gap(px(4.0));
                for (pi, tr) in feed.quick_picks.iter().take(12).enumerate() {
                    let q_search = format!("{} {}", tr.artist, tr.title);
                    picks_col = picks_col.child(
                        div()
                            .id(("disc-pick", pi))
                            .px(px(12.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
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
                            .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(tr.title.clone()))
                            .child(div().text_size(px(12.0)).text_color(p.muted).child(tr.artist.clone())),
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
                            .py(px(8.0))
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
                    .p(px(24.0))
                    .rounded(px(16.0))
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
        content = content.child(render_releases_panel(app, p, cx));
        return home_tab_transition(content.into_any_element(), HomeTab::Releases);
    }

    if app.home_tab == HomeTab::History {
        let mut hist_col = div().flex().flex_col().gap(px(8.0));
        let recent = app.recap_report.recent_track_indices.clone();
        if recent.is_empty() {
            hist_col = hist_col.child(
                div()
                    .p(px(24.0))
                    .rounded(px(16.0))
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
                        .rounded(px(12.0))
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
                                .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(p.text).truncate().child(title))
                                .child(div().text_size(px(12.0)).text_color(p.muted).truncate().child(format!("{artist} · {album}"))),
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
    content = content.child(crate::cover_flow_view::render_cover_flow(app, _window, p, cx));

    // RECENTLY ADDED track table (1:1 Electron Home.jsx, pre-sorted cache — zero per-frame sort)
    if app.home_recent_indices.is_empty() && !app.library.tracks.is_empty() {
        app.rebuild_home_caches();
    }
    let recent_indices = app.home_recent_indices.clone();

    if !recent_indices.is_empty() {
        let play_all_list = recent_indices.clone();
        let mut table = div().flex().flex_col().gap(px(2.0));
        // Header row
        table = table.child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .border_b_1()
                .border_color(p.border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .text_size(px(11.0))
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
                    .py(px(8.0))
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
                    .gap(px(16.0))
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
                                            .text_size(px(12.0))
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
                            .text_size(px(12.0))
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

    // SUGGESTED FOR YOU track table (1:1 Electron Home.jsx — pre-sorted cache)
    let suggested_indices = app.home_suggested_indices.clone();
    if !suggested_indices.is_empty() {
        let play_all_sug = suggested_indices.clone();
        let mut table = div().flex().flex_col().gap(px(2.0));
        table = table.child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .border_b_1()
                .border_color(p.border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.muted2)
                .child(div().w(px(26.0)).text_right().child("#"))
                .child(div().flex_1().min_w_0().child("TITLE"))
                .child(div().w(px(220.0)).child("ALBUM"))
                .child(div().w(px(56.0)).text_right().child("TIME"))
                .child(div().w(px(26.0))),
        );
        let cur_idx = app.current_track_index;
        for (pos, &tidx) in suggested_indices.iter().enumerate() {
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
            let row_queue = suggested_indices.clone();
            table = table.child(
                div()
                    .id(("home-sug-row", pos))
                    .px(px(12.0))
                    .py(px(8.0))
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
                    .gap(px(16.0))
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
                                            .text_size(px(12.0))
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
                            .text_size(px(12.0))
                            .text_color(p.muted)
                            .child(dur),
                    )
                    .child(
                        div()
                            .id(("home-sug-like", pos))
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
                        .child(section_label("SUGGESTED FOR YOU", p))
                        .child(
                            div()
                                .id("home-sug-play-all")
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.accent)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.play_list(play_all_sug.clone(), 0, cx);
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

    // ALBUMS SHELF
    if !app.library.albums.is_empty() {
        let mut albums_row = div()
            .id("home-albums-carousel")
            .flex()
            .flex_row()
            .gap(px(16.0))
            .restrict_scroll_to_axis()
            .overflow_x_scroll();
        for (alb_idx, alb) in app.library.albums.iter().take(10).enumerate() {
            let name = alb.name.clone();
            let artist = alb.artist.clone();
            let art = alb.artwork_path.clone();
            let tint = accent_color_for_index(alb_idx);
            let _ = alb.best_quality;
            albums_row = albums_row.child(
                div()
                    .id(("home-alb", alb_idx))
                    .w(px(176.0))
                    .p(px(8.0))
                    .rounded(px(12.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff0a)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate(NavPage::AlbumDetail(alb_idx), cx);
                    }))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(artwork_box(art.as_deref(), 160.0, 10.0, tint, p))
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
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(artist),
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
                .w(px(222.0))
                .p(px(8.0))
                .rounded(px(12.0))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0xffffff0a)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.play_list(indices.clone(), 0, cx);
                }))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(mix_collage(&artworks, 206.0, accent, p))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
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

#[allow(dead_code)]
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
        .py(px(4.0))
        .rounded(px(8.0))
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
        .w_full()
        .h_full()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(content)
        .with_animation(
            "home-tab-transition",
            Animation::new(Duration::from_millis(240)).with_easing(|t| 1.0 - (1.0 - t).powi(3)),
            |element, progress| element.opacity(progress).pt(px((1.0 - progress) * 8.0)),
        )
        .into_any_element()
}

fn render_releases_panel(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    use lokal_core::releases::{
        discovery_artist_key, format_ago, format_release_date_utc, is_new_release,
    };

    let now_ms = chrono::Utc::now().timestamp_millis();
    let followed_count = app.settings.followed_artists.len();
    let followed_keys: HashSet<String> = app
        .settings
        .followed_artists
        .iter()
        .map(|n| discovery_artist_key(n))
        .collect();

    // Unfollowing an artist removes their releases immediately without a new check.
    let items: Vec<lokal_core::releases::ReleaseItem> = app
        .saved_releases
        .as_ref()
        .map(|s| {
            s.items
                .iter()
                .filter(|r| {
                    let seed = if r.seed_artist.is_empty() {
                        &r.artist
                    } else {
                        &r.seed_artist
                    };
                    followed_keys.contains(&discovery_artist_key(seed))
                        || followed_keys.contains(&discovery_artist_key(&r.artist))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let new_count = items.iter().filter(|r| is_new_release(r, now_ms)).count();
    let checking = app.releases_checking;
    let checked_at = app.saved_releases.as_ref().map(|s| s.checked_at).unwrap_or(0);
    let saved_added = app.saved_releases.as_ref().map(|s| s.added).unwrap_or(0);
    let saved_failures = app.saved_releases.as_ref().map(|s| s.failures).unwrap_or(0);

    let subtitle = if let Some((done, total, added)) = checking {
        if added > 0 {
            format!("Checking releases: {done}/{total} artists · {added} added")
        } else {
            format!("Checking releases: {done}/{total} artists")
        }
    } else if checked_at > 0 {
        let mut parts = vec![format!(
            "Latest {} releases by {} followed artists · checked {}",
            items.len(),
            followed_count,
            format_ago(checked_at, now_ms)
        )];
        if saved_added > 0 {
            parts.push(format!("{saved_added} added"));
        }
        if new_count > 0 {
            parts.push(format!("{new_count} new"));
        }
        if saved_failures > 0 {
            parts.push(format!("{saved_failures} could not be checked"));
        }
        parts.join(" · ")
    } else {
        "The latest 100 releases by the artists you follow, newest first.".to_string()
    };

    let header = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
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
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child("RELEASES"),
                )
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("New from your artists"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .child(subtitle),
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
                        .id("releases-followed-btn")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(999.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .hover(move |s| s.border_color(p.accent).bg(p.surface2))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_followed_artists_modal = true;
                            this.followed_artists_search.clear();
                            this.followed_import_error = None;
                            cx.notify();
                        }))
                        .child(crate::icons::icon(crate::icons::USERS, 13.0, p.text))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text)
                                .child("Followed artists"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(p.muted)
                                .child(format!("{followed_count}")),
                        ),
                )
                .child(if checking.is_some() {
                    div()
                        .id("releases-stop-btn")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(999.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border2)
                        .hover(move |s| s.border_color(p.accent))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.stop_releases_check(cx);
                        }))
                        .child(crate::icons::icon(crate::icons::CLOSE, 12.0, p.accent))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text)
                                .child("Stop"),
                        )
                        .into_any_element()
                } else {
                    let enabled = followed_count > 0;
                    div()
                        .id("releases-refresh-btn")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(999.0))
                        .bg(if enabled { p.accent } else { p.surface2 })
                        .opacity(if enabled { 1.0 } else { 0.45 })
                        .when(enabled, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.opacity(0.9))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_releases_check(cx);
                                }))
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(crate::icons::icon(
                            crate::icons::REFRESH,
                            13.0,
                            if enabled { p.accent_fg } else { p.muted },
                        ))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if enabled { p.accent_fg } else { p.muted })
                                .child(if checked_at > 0 {
                                    "Refresh"
                                } else {
                                    "Check for releases"
                                }),
                        )
                        .into_any_element()
                }),
        );

    let mut panel = div().w_full().flex().flex_col().gap(px(16.0)).child(header);

    if let Some((done, total, _)) = checking {
        let pct = if total > 0 {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        panel = panel.child(
            div()
                .w_full()
                .h(px(4.0))
                .rounded(px(999.0))
                .bg(p.surface2)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(pct))
                        .rounded(px(999.0))
                        .bg(p.accent),
                ),
        );
    }

    if !items.is_empty() {
        let mut list = div().w_full().flex().flex_col().gap(px(4.0));
        for (idx, rel) in items.iter().enumerate() {
            let is_new = is_new_release(rel, now_ms);
            let type_lbl = match rel.release_type.as_str() {
                "single" => "SINGLE",
                "ep" => "EP",
                _ => "ALBUM",
            };
            let date_lbl = format_release_date_utc(&rel.release_date, rel.year);
            let menu_open = app.release_menu_open == Some(idx);
            let rel_open = rel.clone();
            let rel_open_t = rel.clone();
            let rel_play = rel.clone();
            let rel_art = rel.clone();
            let rel_m_open = rel.clone();
            let rel_m_play = rel.clone();
            let rel_m_art = rel.clone();
            let unfollow_name = if rel.seed_artist.is_empty() {
                rel.artist.clone()
            } else {
                rel.seed_artist.clone()
            };

            list = list.child(
                div()
                    .id(("release-row", idx))
                    .relative()
                    .w_full()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(12.0))
                    .hover(move |s| s.bg(p.surface2))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(16.0))
                    .child(
                        div()
                            .w(px(28.0))
                            .flex_shrink_0()
                            .text_right()
                            .text_size(px(12.0))
                            .text_color(p.muted)
                            .child(format!("{}", idx + 1)),
                    )
                    .child(
                        div()
                            .id(("rel-art-btn", idx))
                            .w(px(72.0))
                            .h(px(72.0))
                            .flex_shrink_0()
                            .rounded(px(8.0))
                            .overflow_hidden()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_release_album(&rel_open, cx);
                            }))
                            .child(artwork_box(
                                rel.artwork_url.as_deref(),
                                72.0,
                                8.0,
                                accent_color_for_index(idx),
                                p,
                            )),
                    )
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
                                    .items_center()
                                    .gap(px(8.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .id(("rel-title-btn", idx))
                                            .min_w_0()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .truncate()
                                            .cursor_pointer()
                                            .hover(|s| s.underline())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_release_album(&rel_open_t, cx);
                                            }))
                                            .child(rel.title.clone()),
                                    )
                                    .when(is_new, |d| {
                                        d.child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .rounded(px(999.0))
                                                .bg(p.accent_dim)
                                                .flex_shrink_0()
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(p.accent)
                                                .child("NEW"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .id(("rel-artist-btn", idx))
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .truncate()
                                    .cursor_pointer()
                                    .hover(move |s| s.text_color(p.text).underline())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_release_artist(&rel_art, cx);
                                    }))
                                    .child(rel.artist.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .px(px(4.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(p.border)
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.muted)
                                            .child(type_lbl),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(p.muted)
                                            .child(date_lbl),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id(("rel-play-btn", idx))
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(999.0))
                                    .hover(move |s| s.bg(p.surface))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.play_release_album(&rel_play, cx);
                                    }))
                                    .child(crate::icons::icon(crate::icons::PLAY, 16.0, p.text)),
                            )
                            .child(
                                div()
                                    .id(("rel-more-btn", idx))
                                    .w(px(32.0))
                                    .h(px(32.0))
                                    .rounded(px(999.0))
                                    .hover(move |s| s.bg(p.surface))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.release_menu_open = if this.release_menu_open == Some(idx) {
                                                None
                                            } else {
                                                Some(idx)
                                            };
                                            cx.notify();
                                        }),
                                    )
                                    .child(crate::icons::icon(crate::icons::MORE_HORIZONTAL, 16.0, p.muted)),
                            ),
                    )
                    .when(menu_open, |d| {
                        d.child(
                            div()
                                .id(("rel-menu", idx))
                                .absolute()
                                .top(px(48.0))
                                .right(px(12.0))
                                .w(px(180.0))
                                .p(px(4.0))
                                .rounded(px(12.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(p.border2)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .id(("rel-m-open", idx))
                                        .px(px(12.0))
                                        .py(px(8.0))
                                        .rounded(px(8.0))
                                        .hover(move |s| s.bg(p.surface2))
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(p.text)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.release_menu_open = None;
                                            this.open_release_album(&rel_m_open, cx);
                                        }))
                                        .child("Open Album"),
                                )
                                .child(
                                    div()
                                        .id(("rel-m-play", idx))
                                        .px(px(12.0))
                                        .py(px(8.0))
                                        .rounded(px(8.0))
                                        .hover(move |s| s.bg(p.surface2))
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(p.text)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.release_menu_open = None;
                                            this.play_release_album(&rel_m_play, cx);
                                        }))
                                        .child("Play Release"),
                                )
                                .child(
                                    div()
                                        .id(("rel-m-artist", idx))
                                        .px(px(12.0))
                                        .py(px(8.0))
                                        .rounded(px(8.0))
                                        .hover(move |s| s.bg(p.surface2))
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(p.text)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.release_menu_open = None;
                                            this.open_release_artist(&rel_m_art, cx);
                                        }))
                                        .child("Go to Artist"),
                                )
                                .child(
                                    div()
                                        .id(("rel-m-unfollow", idx))
                                        .px(px(12.0))
                                        .py(px(8.0))
                                        .rounded(px(8.0))
                                        .hover(move |s| s.bg(p.surface2))
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(p.red)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.release_menu_open = None;
                                            this.set_artists_followed(vec![unfollow_name.clone()], false, cx);
                                        }))
                                        .child("Unfollow Artist"),
                                ),
                        )
                    }),
            );
        }
        panel = panel.child(list);
    } else if checking.is_none() {
        let headline = if followed_count == 0 {
            "Follow artists to see their new releases here."
        } else if checked_at > 0 {
            "No dated releases were found."
        } else {
            "See what your artists released lately."
        };
        panel = panel.child(
            div()
                .w_full()
                .px(px(24.0))
                .py(px(48.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .child(crate::icons::icon(crate::icons::DISC, 30.0, p.muted))
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(headline),
                )
                .child(if followed_count == 0 {
                    div()
                        .id("releases-empty-follow-btn")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(999.0))
                        .bg(p.accent)
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_followed_artists_modal = true;
                            cx.notify();
                        }))
                        .child(crate::icons::icon(crate::icons::USERS, 13.0, p.accent_fg))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .child("Choose artists to follow"),
                        )
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .child("Refresh checks each followed artist's catalogue (Deezer & iTunes/YouTube Music).")
                        .into_any_element()
                }),
        );
    }

    panel.into_any_element()
}

pub struct TrackListHero {
    pub artwork: Option<String>,
    pub badge: String,
    pub title: String,
    pub subtitle: String,
    pub tint: lokal_core::model::RgbColor,
    pub back_target: NavPage,
    pub back_label: &'static str,
    pub playlist_id: Option<String>,
    pub playlist_mosaic: Vec<String>,
    pub is_liked: bool,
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

    let has_hero = hero.is_some();
    let mut root = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .px(px(32.0))
        .pt(px(24.0))
        .pb(px(0.0))
        .gap(px(16.0));

    if let Some(h) = hero {
        let back_page = h.back_target.clone();
        let pl_id_settings = h.playlist_id.clone();
        let cover_el = if h.is_liked || !h.playlist_mosaic.is_empty() || h.playlist_id.is_some() {
            crate::widgets::playlist_cover_box(
                h.artwork.as_deref(),
                &h.playlist_mosaic,
                132.0,
                12.0,
                h.is_liked,
                h.tint,
                p,
            )
        } else {
            artwork_box(h.artwork.as_deref(), 132.0, 14.0, h.tint, p)
        };
        root = root.child(
            div()
                .w_full()
                .p(px(24.0))
                .rounded(px(16.0))
                .bg(mix_card_gradient(h.tint))
                .border_1()
                .border_color(rgba(0xffffff20))
                .flex()
                .flex_row()
                .items_end()
                .gap(px(24.0))
                .child(cover_el)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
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
                                        .child(
                                            div()
                                                .id("hero-back-btn")
                                                .px(px(12.0))
                                                .py(px(4.0))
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
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgba(0xffffffbb))
                                                .child(h.badge),
                                        ),
                                )
                                .when_some(pl_id_settings, |d, pid| {
                                    d.child(
                                        div()
                                            .id("hero-playlist-settings-btn")
                                            .px(px(12.0))
                                            .py(px(4.0))
                                            .rounded(px(999.0))
                                            .bg(rgba(0x00000055))
                                            .border_1()
                                            .border_color(rgba(0xffffff33))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgba(0x00000088)))
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(gpui::rgb(0xffffff))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_playlist_settings(&pid, cx);
                                            }))
                                            .child("Settings"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(32.0))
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
                                .pt(px(8.0))
                                .flex()
                                .flex_row()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .id("hero-play-btn")
                                        .px(px(16.0))
                                        .py(px(8.0))
                                        .rounded(px(999.0))
                                        .bg(p.accent)
                                        .text_size(px(13.0))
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
                                        .text_size(px(13.0))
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
                                            .px(px(16.0))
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
                                            .px(px(16.0))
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
                                            .px(px(16.0))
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
        // Compact Electron-style header bar: Title on left, compact filter/sort/view controls on right
        let qf_active = app.quality_filter != QualityFilter::All;
        let qf_label = if qf_active {
            app.quality_filter.label().to_string()
        } else {
            "All qualities".to_string()
        };
        let mut filters = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(8.0))
            .flex_shrink_0()
            .child(
                div()
                    .id("quality-cycle-btn")
                    .px(px(12.0))
                    .py(px(4.0))
                    .rounded(px(8.0))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(if qf_active { p.accent } else { p.border })
                    .text_size(px(12.0))
                    .text_color(if qf_active { p.accent } else { p.muted })
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.surface3))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let all = QualityFilter::ALL;
                        let pos = all.iter().position(|&x| x == this.quality_filter).unwrap_or(0);
                        this.set_quality_filter(all[(pos + 1) % all.len()], cx);
                    }))
                    .child(format!("{qf_label} ▾")),
            )
            .child(
                div()
                    .id("sort-cycle-btn")
                    .px(px(12.0))
                    .py(px(4.0))
                    .rounded(px(8.0))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(12.0))
                    .text_color(p.muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.surface3).text_color(p.text))
                    .on_click(cx.listener(|this, _, _, cx| this.cycle_sort(cx)))
                    .child(format!("{sort_label} ▾")),
            );

        if show_folder_bar {
            filters = filters.child(
                div()
                    .flex()
                    .flex_row()
                    .p(px(2.0))
                    .rounded(px(8.0))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .id("lib-view-tracks")
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
                            .bg(if !app.library_folders_mode {
                                p.accent_dim
                            } else {
                                rgba(0x00000000)
                            })
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if !app.library_folders_mode {
                                p.accent
                            } else {
                                p.muted
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library_folders_mode = false;
                                cx.notify();
                            }))
                            .child("Tracks"),
                    )
                    .child(
                        div()
                            .id("lib-view-folders")
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
                            .bg(if app.library_folders_mode {
                                p.accent_dim
                            } else {
                                rgba(0x00000000)
                            })
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if app.library_folders_mode {
                                p.accent
                            } else {
                                p.muted
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library_folders_mode = true;
                                cx.notify();
                            }))
                            .child("Folders"),
                    ),
            );
        }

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
                                .text_size(px(20.0))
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
                                .py(px(8.0))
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
                                .px(px(16.0))
                                .py(px(8.0))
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
                    .text_size(px(15.0))
                    .text_color(p.muted)
                    .child("No tracks match the current filter/search."),
            );
        }
        return root.into_any_element();
    }

    // Online Artist / Album catalogue enrichment panel
    if let Some(ref page) = app.online_artist_page {
        use crate::app::ArtistReleaseFilter;
        let mut filter_bar = div().flex().flex_row().gap(px(8.0));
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
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(12.0))
                    .text_color(p.text)
                    .child(format!("{} ({})", alb.title, alb.year.map(|y| y.to_string()).unwrap_or_else(|| alb.kind.clone()))),
            );
        }
        root = root.child(
            div()
                .p(px(16.0))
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
                .p(px(16.0))
                .rounded(px(12.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.accent)
                .flex()
                .flex_col()
                .gap(px(8.0))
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
            .px(px(16.0))
            .py(px(8.0))
            .rounded(px(12.0))
            .bg(p.accent_dim)
            .border_1()
            .border_color(p.accent)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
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
            let mut pl_row = div().flex().flex_row().flex_wrap().gap(px(8.0));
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
            bar = div().flex().flex_col().gap(px(8.0)).child(bar).child(pl_row);
        }
        root = root.child(bar);
    }

    // Folders browser view (toggled from header segmented control)
    if show_folder_bar && app.library_folders_mode {
        if !app.library_folder_prefix.is_empty() {
            root = root.child(
                div().flex().child(
                    pill_button("↑ All Folders", false, p)
                        .id("lib-folder-up")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.library_folder_prefix.clear();
                            cx.notify();
                        })),
                ),
            );
        }
        let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        for t in &app.library.tracks {
            let parent = std::path::Path::new(&t.file_path)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Unknown".into());
            *counts.entry(parent).or_insert(0) += 1;
        }
        let mut fcol = div()
            .id("lib-folders-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(px(16.0))
            .flex()
            .flex_col()
            .gap(px(8.0));
        for (fi, (folder, n)) in counts.into_iter().enumerate() {
            let f_sel = folder.clone();
            fcol = fcol.child(
                div()
                    .id(("lib-folder-row", fi))
                    .px(px(16.0))
                    .py(px(8.0))
                    .rounded(px(12.0))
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
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(12.0))
                            .child(crate::icons::icon(crate::icons::FOLDER, 14.5, p.muted))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(13.0))
                                    .text_color(p.text)
                                    .truncate()
                                    .child(folder),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child(format!("{n} track(s)")),
                    ),
            );
        }
        root = root.child(fcol);
        return root.into_any_element();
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
        .gap(px(16.0))
        .child(
            div()
                .id("export-m3u-list")
                .text_size(px(12.0))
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
                .rounded(px(8.0))
                .bg(if confirming_delete {
                    p.red
                } else {
                    rgba(0x00000000)
                })
                .text_size(px(12.0))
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
                    .text_size(px(12.0))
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

    let floating_bar = app.settings.player_bar_surface != "off";
    let mut left_actions = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .when(!has_hero, |d| {
            d.child(
                div()
                    .id("play-all-list")
                    .px(px(16.0))
                    .py(px(8.0))
                    .rounded(px(999.0))
                    .bg(p.accent)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.accent_fg)
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let list = this.filtered_tracks.clone();
                        this.play_list(list, 0, cx);
                    }))
                    .child(crate::icons::icon(crate::icons::PLAY, 12.0, p.accent_fg))
                    .child("Play All"),
            )
            .child(
                div()
                    .id("shuffle-all-list")
                    .px(px(16.0))
                    .py(px(8.0))
                    .rounded(px(999.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .hover(move |s| s.bg(p.surface2).border_color(p.border2))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text)
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let list = this.filtered_tracks.clone();
                        this.queue.shuffle = true;
                        this.play_list(list, 0, cx);
                    }))
                    .child(crate::icons::icon(crate::icons::SHUFFLE, 12.5, p.muted))
                    .child("Shuffle"),
            )
        })
        .child(
            div()
                .text_size(px(12.0))
                .text_color(p.muted)
                .pl(px(4.0))
                .child(format!("{count} tracks")),
        );
    let _ = &mut left_actions;

    root = root.child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(left_actions)
            .child(action_bar),
    );

    // Column Headers (1:1 Electron library.webp)
    root = root.child(
        div()
            .w_full()
            .px(px(12.0))
            .pb(px(8.0))
            .border_b_1()
            .border_color(p.border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.muted2)
            .child(div().w(px(30.0)).text_right().child("#"))
            .child(div().flex_1().min_w_0().child("TITLE"))
            .child(div().w(px(220.0)).child("ALBUM"))
            .child(div().w(px(90.0)).child("QUALITY"))
            .child(div().w(px(52.0)).text_right().child("TIME"))
            .child(div().w(px(62.0))),
    );

    let view_entity = cx.entity().clone();
    let list_spacer = if floating_bar { 2 } else { 0 };
    let list_el = uniform_list("library-uniform-list", count + list_spacer, move |range, _window, cx| {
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
            if row_pos >= count {
                rows.push(div().id(("track-spacer", row_pos)).h(px(row_h)).w_full());
                continue;
            }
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
            let tier = track.quality_tier;
            let dur_str = format_duration(track.duration_secs);
            let liked = track.liked;
            let tint = accent_color_for_index(track_idx);

            let ent_play = view_entity.clone();
            let ent_like = view_entity.clone();
            let ent_rm = view_entity.clone();
            let ent_ctx_r = view_entity.clone();
            let ent_ctx_btn = view_entity.clone();

            let mut row = div()
                .id(("track-row", row_pos))
                .h(px(row_h))
                .w_full()
                .px(px(12.0))
                .rounded(px(8.0))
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
                        .w(px(30.0))
                        .flex()
                        .justify_end()
                        .child(if is_current && is_playing {
                            crate::icons::icon(crate::icons::PLAY, 12.0, p.accent)
                        } else {
                            div()
                                .text_size(px(12.0))
                                .font_weight(if is_current {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_current { p.accent } else { p.muted })
                                .child(format!("{}", row_pos + 1))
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
                        .child(artwork_box(art.as_deref(), art_sz, 6.0, tint, p))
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
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if is_current { p.accent } else { p.text })
                                        .truncate()
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(p.muted)
                                        .truncate()
                                        .child(artist),
                                ),
                        ),
                )
                .child(
                    div()
                        .w(px(220.0))
                        .text_size(px(13.0))
                        .text_color(p.muted)
                        .truncate()
                        .child(album),
                )
                .child(div().w(px(90.0)).flex().items_center().child(quality_badge(tier, p)))
                .child(
                    div()
                        .w(px(52.0))
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .text_right()
                        .child(dur_str),
                )
                .child(
                    div()
                        .w(px(62.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id(("like-btn", row_pos))
                                .w(px(26.0))
                                .h(px(26.0))
                                .rounded(px(8.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(move |s| s.bg(p.surface3))
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    ent_like.update(cx, |this, cx| {
                                        this.toggle_like(track_idx, cx);
                                    });
                                })
                                .child(crate::icons::icon(
                                    if liked {
                                        crate::icons::HEART_FILLED
                                    } else {
                                        crate::icons::HEART
                                    },
                                    14.0,
                                    if liked { p.accent } else { p.muted2 },
                                )),
                        )
                        .child(
                            div()
                                .id(("more-btn", row_pos))
                                .w(px(26.0))
                                .h(px(26.0))
                                .rounded(px(8.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(move |s| s.bg(p.surface3))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    move |ev: &gpui::MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        let pos = ev.position;
                                        ent_ctx_btn.update(cx, |this, cx| {
                                            this.open_context_menu(track_idx, Some(row_pos), pos, cx);
                                        });
                                    },
                                )
                                .child(crate::icons::icon(
                                    crate::icons::MORE_HORIZONTAL,
                                    15.0,
                                    p.muted,
                                )),
                        ),
                );

            if in_user_pl {
                row = row.child(
                    div()
                        .id(("rm-pl-btn", row_pos))
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(p.surface3))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            let tid = track_id.clone();
                            ent_rm.update(cx, |this, cx| {
                                this.remove_track_from_active_playlist(&tid, cx);
                            });
                        })
                        .child(crate::icons::icon(crate::icons::CLOSE, 12.0, p.muted2)),
                );
            }
            rows.push(row);
        }
        rows
    })
    .flex_1()
    .min_h_0()
    .w_full()
    .track_scroll(&app.library_scroll)
    .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
        let h = crate::smooth_scroll::uniform_base_handle(&this.library_scroll);
        if this.library_smooth.handle_wheel(ev, &h, window) {
            cx.stop_propagation();
            cx.notify();
        }
    }));

    root = root.child(list_el);
    root.into_any_element()
}

pub fn render_albums(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    use lokal_core::model::ReleaseKind;

    let p = app.palette();
    let q_raw = if !app.albums_search.is_empty() {
        app.albums_search.clone()
    } else {
        app.search_query.clone()
    };
    let q = q_raw.trim().to_ascii_lowercase();
    let show_albums = app.settings.album_show_albums;
    let show_eps = app.settings.album_show_eps;
    let show_singles = app.settings.album_show_singles;
    let sort_mode = app.settings.album_sort_mode.clone();

    let mut count_albums = 0usize;
    let mut count_eps = 0usize;
    let mut count_singles = 0usize;
    let mut base_matches: Vec<usize> = Vec::new();
    for (idx, alb) in app.library.albums.iter().enumerate() {
        let hit = q.is_empty()
            || alb.name.to_ascii_lowercase().contains(&q)
            || alb.artist.to_ascii_lowercase().contains(&q);
        if !hit {
            continue;
        }
        match alb.release_kind {
            ReleaseKind::Album => count_albums += 1,
            ReleaseKind::Ep => count_eps += 1,
            ReleaseKind::Single => count_singles += 1,
        }
        base_matches.push(idx);
    }

    let mut matching: Vec<usize> = base_matches
        .into_iter()
        .filter(|&idx| match app.library.albums[idx].release_kind {
            ReleaseKind::Album => show_albums,
            ReleaseKind::Ep => show_eps,
            ReleaseKind::Single => show_singles,
        })
        .collect();

    match sort_mode.as_str() {
        "newest" => matching.sort_by(|&a, &b| {
            let la = &app.library.albums[a];
            let lb = &app.library.albums[b];
            lb.added_at
                .cmp(&la.added_at)
                .then_with(|| lb.year.unwrap_or(0).cmp(&la.year.unwrap_or(0)))
                .then_with(|| la.name.to_ascii_lowercase().cmp(&lb.name.to_ascii_lowercase()))
        }),
        "artist" => matching.sort_by(|&a, &b| {
            let la = &app.library.albums[a];
            let lb = &app.library.albums[b];
            la.artist
                .to_ascii_lowercase()
                .cmp(&lb.artist.to_ascii_lowercase())
                .then_with(|| la.name.to_ascii_lowercase().cmp(&lb.name.to_ascii_lowercase()))
        }),
        "year" => matching.sort_by(|&a, &b| {
            let la = &app.library.albums[a];
            let lb = &app.library.albums[b];
            lb.year
                .unwrap_or(0)
                .cmp(&la.year.unwrap_or(0))
                .then_with(|| la.name.to_ascii_lowercase().cmp(&lb.name.to_ascii_lowercase()))
        }),
        "tracks" => matching.sort_by(|&a, &b| {
            app.library.albums[b]
                .track_indices
                .len()
                .cmp(&app.library.albums[a].track_indices.len())
                .then_with(|| {
                    app.library.albums[a]
                        .name
                        .to_ascii_lowercase()
                        .cmp(&app.library.albums[b].name.to_ascii_lowercase())
                })
        }),
        _ => {}
    }

    let main_w: f32 = app
        .main_content_bounds
        .get()
        .map(|b| f32::from(b.size.width))
        .unwrap_or(920.0);
    let card_w = 188.0f32;
    let gap = 16.0f32;
    let avail_w = (main_w - 64.0).max(400.0);
    let cols = ((avail_w + gap) / (card_w + gap)).floor().clamp(2.0, 8.0) as usize;
    let floating_bar = app.settings.player_bar_surface != "off";
    let alb_spacer = if floating_bar { 1 } else { 0 };
    let total_label = matching.len();

    // Strictly homogeneous rows inside `uniform_list` (GPUI sizes all rows from row 0!)
    // so cards NEVER overlap. Release types are filtered/counted via the header pills above.
    enum AlbRow {
        Cards(Vec<usize>),
        Spacer,
    }
    let mut plan: Vec<AlbRow> = Vec::new();
    for chunk in matching.chunks(cols) {
        plan.push(AlbRow::Cards(chunk.to_vec()));
    }
    if alb_spacer > 0 {
        plan.push(AlbRow::Spacer);
    }
    let plan = std::sync::Arc::new(plan);
    let plan_len = plan.len();
    let view_entity = cx.entity().clone();

    let grid = uniform_list("albums-uniform-grid", plan_len, move |range, _window, cx| {
        let app_ref = view_entity.read(cx);
        let p = app_ref.palette();
        let mut rows = Vec::with_capacity(range.len());

        for r in range {
            let Some(entry) = plan.get(r) else {
                rows.push(div().w_full().h(px(236.0)));
                continue;
            };
            match entry {
                AlbRow::Spacer => {
                    rows.push(div().w_full().h(px(236.0)));
                }
                AlbRow::Cards(items) => {
                    let mut row = div()
                        .w_full()
                        .pb(px(16.0))
                        .flex()
                        .flex_row()
                        .gap(px(gap));
                    for &idx in items {
                        if let Some(alb) = app_ref.library.albums.get(idx) {
                            let name = alb.name.clone();
                            let artist = alb.artist.clone();
                            let art = alb.artwork_path.clone();
                            let tracks_n = alb.track_indices.len();
                            let yr_str = alb.year.map(|y| format!(" · {y}")).unwrap_or_default();
                            let tint = accent_color_for_index(idx);
                            let ent = view_entity.clone();
                            let ent_play = view_entity.clone();
                            let first_track = alb.track_indices.first().copied();
                            row = row.child(
                                div()
                                    .id(("alb-card", idx))
                                    .relative()
                                    .flex_1()
                                    .min_w_0()
                                    .p(px(8.0))
                                    .rounded(px(12.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xffffff0d)))
                                    .on_click(move |_, _, cx| {
                                        ent.update(cx, |this, cx| {
                                            this.navigate(NavPage::AlbumDetail(idx), cx);
                                        });
                                    })
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .relative()
                                            .w_full()
                                            .flex()
                                            .justify_center()
                                            .child(artwork_box(art.as_deref(), 168.0, 12.0, tint, p))
                                            .when_some(first_track, |d, ft| {
                                                d.child(
                                                    div()
                                                        .id(("alb-play", idx))
                                                        .absolute()
                                                        .right(px(12.0))
                                                        .bottom(px(8.0))
                                                        .w(px(32.0))
                                                        .h(px(32.0))
                                                        .rounded(px(999.0))
                                                        .bg(p.accent)
                                                        .hover(|s| s.opacity(0.9))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                            cx.stop_propagation();
                                                            ent_play.update(cx, |this, cx| {
                                                                if let Some(a) = this.library.albums.get(idx) {
                                                                    this.queue.set_queue(a.track_indices.clone(), 0);
                                                                }
                                                                this.start_track_index(ft, cx);
                                                            });
                                                        })
                                                        .child(crate::icons::icon(crate::icons::PLAY, 12.0, p.accent_fg)),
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
                                                    .text_color(p.text)
                                                    .truncate()
                                                    .child(name),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(p.muted)
                                                    .truncate()
                                                    .child(format!("{artist}{yr_str} · {tracks_n}")),
                                            ),
                                    ),
                            );
                        }
                    }
                    for _ in items.len()..cols {
                        row = row.child(div().flex_1().min_w_0());
                    }
                    rows.push(row);
                }
            }
        }
        rows
    })
    .flex_1()
    .min_h_0()
    .w_full()
    .track_scroll(&app.albums_scroll)
    .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
        let h = crate::smooth_scroll::uniform_base_handle(&this.albums_scroll);
        if this.albums_smooth.handle_wheel(ev, &h, window) {
            cx.stop_propagation();
            cx.notify();
        }
    }));

    let search_active = app.input_target == crate::app::TextInputTarget::AlbumsSearch;
    let search_disp = if app.albums_search.is_empty() {
        if search_active { "Search albums, singles, EPs…|".into() } else { "Search albums, singles, EPs…".into() }
    } else if search_active {
        format!("{}|", app.albums_search)
    } else {
        app.albums_search.clone()
    };

    let mut sort_pills = div().flex().flex_row().items_center().gap(px(4.0));
    for (sort_idx, (key, lbl)) in [
        ("default", "A–Z"),
        ("newest", "Newest"),
        ("artist", "Artist"),
        ("year", "Year"),
        ("tracks", "Tracks"),
    ]
    .iter()
    .enumerate()
    {
        let active = sort_mode == *key;
        let k = (*key).to_string();
        sort_pills = sort_pills.child(
            div()
                .id(("alb-sort", sort_idx))
                .px(px(12.0))
                .py(px(4.0))
                .rounded(px(999.0))
                .cursor_pointer()
                .bg(if active { rgba(0xffffff18) } else { p.surface })
                .border_1()
                .border_color(if active { p.accent } else { p.border })
                .text_size(px(11.0))
                .font_weight(if active { FontWeight::BOLD } else { FontWeight::NORMAL })
                .text_color(if active { p.accent } else { p.muted })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.album_sort_mode = k.clone();
                    this.save_settings();
                    cx.notify();
                }))
                .child(*lbl),
        );
    }

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .px(px(32.0))
        .pt(px(24.0))
        .pb(px(0.0))
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_end()
                .justify_between()
                .gap(px(16.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.muted2)
                                .child("COLLECTION"),
                        )
                        .child(
                            div()
                                .text_size(px(24.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("ALBUMS"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child(format!("{total_label} visible releases")),
                        ),
                )
                .child(
                    div()
                        .id("alb-search-box")
                        .w(px(260.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(12.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(if search_active { p.accent } else { p.border })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_text()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.input_target = crate::app::TextInputTarget::AlbumsSearch;
                            this.text_selected_all = false;
                            cx.notify();
                        }))
                        .child(crate::icons::icon(crate::icons::SEARCH, 13.0, p.muted))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.0))
                                .text_color(if app.albums_search.is_empty() { p.muted2 } else { p.text })
                                .truncate()
                                .child(search_disp),
                        ),
                ),
        )
        .child(
            div()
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
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            pill_button(format!("Albums ({count_albums})"), show_albums, p)
                                .id("alb-filter-albums")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.album_show_albums = !this.settings.album_show_albums;
                                    this.save_settings();
                                    cx.notify();
                                })),
                        )
                        .child(
                            pill_button(format!("EPs ({count_eps})"), show_eps, p)
                                .id("alb-filter-eps")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.album_show_eps = !this.settings.album_show_eps;
                                    this.save_settings();
                                    cx.notify();
                                })),
                        )
                        .child(
                            pill_button(format!("Singles ({count_singles})"), show_singles, p)
                                .id("alb-filter-singles")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.album_show_singles = !this.settings.album_show_singles;
                                    this.save_settings();
                                    cx.notify();
                                })),
                        ),
                )
                .child(sort_pills),
        )
        .child(grid)
        .into_any_element()
}

pub fn render_artists(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.palette();
    let q_raw = if !app.artists_search.is_empty() {
        app.artists_search.clone()
    } else {
        app.search_query.clone()
    };
    let q = q_raw.trim().to_ascii_lowercase();
    let followed_only = app.settings.artist_followed_only;
    let main_only = app.settings.artist_main_only;
    let sort_mode = app.settings.artist_sort_mode.clone();
    let density = app.settings.artist_density.clone();

    let followed_keys: std::collections::HashSet<String> = app
        .settings
        .followed_artists
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();

    let mut matching: Vec<usize> = app
        .library
        .artists
        .iter()
        .enumerate()
        .filter(|(_, art)| {
            if !q.is_empty() && !art.name.to_ascii_lowercase().contains(&q) {
                return false;
            }
            if followed_only && !followed_keys.contains(&art.name.trim().to_ascii_lowercase()) {
                return false;
            }
            if main_only && !art.is_main_artist {
                return false;
            }
            true
        })
        .map(|(idx, _)| idx)
        .collect();

    match sort_mode.as_str() {
        "name" => matching.sort_by(|&a, &b| {
            app.library.artists[a]
                .name
                .to_ascii_lowercase()
                .cmp(&app.library.artists[b].name.to_ascii_lowercase())
        }),
        "plays" => matching.sort_by(|&a, &b| {
            app.library.artists[b]
                .total_plays
                .cmp(&app.library.artists[a].total_plays)
                .then_with(|| {
                    app.library.artists[a]
                        .name
                        .to_ascii_lowercase()
                        .cmp(&app.library.artists[b].name.to_ascii_lowercase())
                })
        }),
        _ => matching.sort_by(|&a, &b| {
            app.library.artists[b]
                .track_indices
                .len()
                .cmp(&app.library.artists[a].track_indices.len())
                .then_with(|| {
                    app.library.artists[a]
                        .name
                        .to_ascii_lowercase()
                        .cmp(&app.library.artists[b].name.to_ascii_lowercase())
                })
        }),
    }

    let main_w: f32 = app
        .main_content_bounds
        .get()
        .map(|b| f32::from(b.size.width))
        .unwrap_or(920.0);
    let avail_w = (main_w - 64.0).max(400.0);
    let gap = if density == "compact" { 12.0f32 } else { 16.0f32 };
    let card_w = if density == "compact" { 124.0f32 } else { 172.0f32 };
    let art_sz = if density == "compact" { 96.0f32 } else { 128.0f32 };
    let cols = if density == "list" {
        2
    } else {
        ((avail_w + gap) / (card_w + gap)).floor().clamp(2.0, 10.0) as usize
    };
    let floating_bar = app.settings.player_bar_surface != "off";
    let total_label = matching.len();

    // Strictly homogeneous rows inside `uniform_list` (GPUI sizes all rows from row 0!)
    // so artist portraits NEVER overlap. Top-ranked artists show crisp #1..#8 badges.
    enum ArtRow {
        Cards(Vec<usize>, bool),
        ListRows(Vec<usize>),
        Spacer,
    }
    let mut plan: Vec<ArtRow> = Vec::new();
    let show_ranked_top = q.is_empty() && !followed_only && sort_mode == "plays";
    if density == "list" {
        for chunk in matching.chunks(2) {
            plan.push(ArtRow::ListRows(chunk.to_vec()));
        }
    } else {
        for (ri, chunk) in matching.chunks(cols).enumerate() {
            plan.push(ArtRow::Cards(chunk.to_vec(), show_ranked_top && ri == 0));
        }
    }
    if floating_bar {
        plan.push(ArtRow::Spacer);
    }

    let plan = std::sync::Arc::new(plan);
    let plan_len = plan.len();
    let view_entity = cx.entity().clone();
    let is_compact = density == "compact";

    let row_fallback_h = if density == "list" { 64.0 } else if is_compact { 160.0 } else { 208.0 };
    let grid = uniform_list("artists-uniform-grid", plan_len, move |range, _window, cx| {
        let app_ref = view_entity.read(cx);
        let p = app_ref.palette();
        let mut rows = Vec::with_capacity(range.len());

        for r in range {
            let Some(entry) = plan.get(r) else {
                rows.push(div().w_full().h(px(row_fallback_h)));
                continue;
            };
            match entry {
                ArtRow::Spacer => rows.push(div().w_full().h(px(row_fallback_h))),
                ArtRow::ListRows(items) => {
                    let mut row = div().w_full().pb(px(8.0)).flex().flex_row().gap(px(16.0));
                    for &idx in items {
                        if let Some(art) = app_ref.library.artists.get(idx) {
                            let name = art.name.clone();
                            let cover = art.artwork_path.clone();
                            let meta = format!("{} albums · {} tracks", art.album_count, art.track_indices.len());
                            let tint = accent_color_for_index(idx + 2);
                            let ent = view_entity.clone();
                            row = row.child(
                                div()
                                    .id(("artist-row", idx))
                                    .flex_1()
                                    .min_w_0()
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .rounded(px(12.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xffffff0d)))
                                    .on_click(move |_, _, cx| {
                                        ent.update(cx, |this, cx| {
                                            this.navigate(NavPage::ArtistDetail(idx), cx);
                                        });
                                    })
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(12.0))
                                    .child(artwork_box(cover.as_deref(), 40.0, 999.0, tint, p))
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
                                                    .text_color(p.text)
                                                    .truncate()
                                                    .child(name),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(p.muted)
                                                    .truncate()
                                                    .child(meta),
                                            ),
                                    ),
                            );
                        }
                    }
                    for _ in items.len()..2 {
                        row = row.child(div().flex_1().min_w_0());
                    }
                    rows.push(row);
                }
                ArtRow::Cards(items, ranked) => {
                    let mut row = div().w_full().pb(px(16.0)).flex().flex_row().gap(px(gap));
                    for (slot, &idx) in items.iter().enumerate() {
                        if let Some(art) = app_ref.library.artists.get(idx) {
                            let name = art.name.clone();
                            let cover = art.artwork_path.clone();
                            let meta = if is_compact {
                                format!("{} tracks", art.track_indices.len())
                            } else {
                                format!("{} albums · {} tracks", art.album_count, art.track_indices.len())
                            };
                            let tint = accent_color_for_index(idx + 2);
                            let ent = view_entity.clone();
                            row = row.child(
                                div()
                                    .id(("artist-card", idx + if *ranked { 100_000 } else { 0 }))
                                    .relative()
                                    .flex_1()
                                    .min_w_0()
                                    .p(px(if is_compact { 8.0 } else { 12.0 }))
                                    .rounded(px(16.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xffffff0a)))
                                    .on_click(move |_, _, cx| {
                                        ent.update(cx, |this, cx| {
                                            this.navigate(NavPage::ArtistDetail(idx), cx);
                                        });
                                    })
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when(*ranked, |d| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .top(px(8.0))
                                                .left(px(8.0))
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .rounded(px(999.0))
                                                .bg(p.accent)
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(p.accent_fg)
                                                .child(format!("#{}", slot + 1)),
                                        )
                                    })
                                    .child(artwork_box(cover.as_deref(), art_sz, 999.0, tint, p))
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .text_size(px(if is_compact { 12.0 } else { 13.0 }))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.text)
                                                    .truncate()
                                                    .child(name),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(p.muted)
                                                    .truncate()
                                                    .child(meta),
                                            ),
                                    ),
                            );
                        }
                    }
                    for _ in items.len()..cols {
                        row = row.child(div().flex_1().min_w_0());
                    }
                    rows.push(row);
                }
            }
        }
        rows
    })
    .flex_1()
    .min_h_0()
    .w_full()
    .track_scroll(&app.artists_scroll)
    .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
        let h = crate::smooth_scroll::uniform_base_handle(&this.artists_scroll);
        if this.artists_smooth.handle_wheel(ev, &h, window) {
            cx.stop_propagation();
            cx.notify();
        }
    }));

    let search_active = app.input_target == crate::app::TextInputTarget::ArtistsSearch;
    let search_disp = if app.artists_search.is_empty() {
        if search_active { "Search artists…|".into() } else { "Search artists…".into() }
    } else if search_active {
        format!("{}|", app.artists_search)
    } else {
        app.artists_search.clone()
    };

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .px(px(32.0))
        .pt(px(24.0))
        .pb(px(0.0))
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_end()
                .justify_between()
                .gap(px(16.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.muted2)
                                .child("COLLECTION"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_size(px(24.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.text)
                                        .child("ARTISTS"),
                                )
                                .child(
                                    div()
                                        .id("artists-history-btn")
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(999.0))
                                        .bg(p.surface)
                                        .border_1()
                                        .border_color(p.border)
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(p.muted)
                                        .hover(|s| s.text_color(p.text))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.home_tab = HomeTab::History;
                                            this.navigate(NavPage::Home, cx);
                                        }))
                                        .child("History"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child(if followed_only {
                                    format!("{total_label} followed artists")
                                } else {
                                    format!("{total_label} artists")
                                }),
                        ),
                )
                .child(
                    div()
                        .id("art-search-box")
                        .w(px(240.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(12.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(if search_active { p.accent } else { p.border })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_text()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.input_target = crate::app::TextInputTarget::ArtistsSearch;
                            this.text_selected_all = false;
                            cx.notify();
                        }))
                        .child(crate::icons::icon(crate::icons::SEARCH, 13.0, p.muted))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.0))
                                .text_color(if app.artists_search.is_empty() { p.muted2 } else { p.text })
                                .truncate()
                                .child(search_disp),
                        ),
                ),
        )
        .child(
            div()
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
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            pill_button("All", !followed_only, p)
                                .id("art-filter-all")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.artist_followed_only = false;
                                    this.save_settings();
                                    cx.notify();
                                })),
                        )
                        .child(
                            pill_button("Followed", followed_only, p)
                                .id("art-filter-followed")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.artist_followed_only = true;
                                    this.save_settings();
                                    cx.notify();
                                })),
                        )
                        .child(
                            pill_button("Main Only", main_only, p)
                                .id("art-filter-main")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.artist_main_only = !this.settings.artist_main_only;
                                    this.save_settings();
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    pill_button("A–Z", sort_mode == "name", p)
                                        .id("art-sort-name")
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.artist_sort_mode = "name".into();
                                            this.save_settings();
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    pill_button("Tracks", sort_mode == "tracks", p)
                                        .id("art-sort-tracks")
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.artist_sort_mode = "tracks".into();
                                            this.save_settings();
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    pill_button("Plays", sort_mode == "plays", p)
                                        .id("art-sort-plays")
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.artist_sort_mode = "plays".into();
                                            this.save_settings();
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    pill_button("Grid", density == "grid", p)
                                        .id("art-view-grid")
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.artist_density = "grid".into();
                                            this.save_settings();
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    pill_button("Compact", density == "compact", p)
                                        .id("art-view-compact")
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.artist_density = "compact".into();
                                            this.save_settings();
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    pill_button("List", density == "list", p)
                                        .id("art-view-list")
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.artist_density = "list".into();
                                            this.save_settings();
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        )
        .child(grid)
        .into_any_element()
}

pub fn render_quality_audit(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.palette();
    let main_w: f32 = app.main_content_bounds.get().map(|b| f32::from(b.size.width)).unwrap_or(920.0);
    let lm = crate::design_tokens::LayoutMetrics::for_width(main_w);
    let floating_bar = app.settings.player_bar_surface != "off";
    let s = app.library.stats.clone();
    let total = s.total_tracks.max(1);

    // 3x2 6-tier grid matching Electron Quality.jsx (adaptive 2 cols Compact / 3 cols Medium+)
    let tiers: [(QualityTier, QualityFilter, usize, &str, &str); 6] = [
        (QualityTier::Atmos, QualityFilter::HiRes, s.atmos_count, "DOLBY ATMOS", "Verified E-AC-3 JOC spatial file"),
        (QualityTier::HiRes, QualityFilter::HiRes, s.hires_count, "HI-RES", "Above CD quality"),
        (QualityTier::Lossless, QualityFilter::Lossless, s.lossless_count, "LOSSLESS", "CD quality (16-bit / 44.1–48 kHz)"),
        (QualityTier::High, QualityFilter::High, s.high_count, "HIGH", "Lossy, 256 kbps and up"),
        (QualityTier::Low, QualityFilter::Low, s.low_count, "LOW", "Lossy, under 256 kbps"),
        (QualityTier::Suspect, QualityFilter::Suspect, s.suspect_count, "SUSPECT", "FLAC made from a lossy file"),
    ];

    let mut grid = div().flex().flex_col().gap(px(lm.gutter));
    for chunk in tiers.chunks(lm.quality_cols) {
        let mut row = div().flex().flex_row().gap(px(lm.gutter));
        for (ci, (tier, qf, count, label, desc)) in chunk.iter().enumerate() {
            let pct = (*count * 100) / total;
            let (bg_t, border_t, fg) = p.quality_colors(*tier);
            let qf_copy = *qf;
            let idx = (tier.rank() as usize) * 10 + ci;
            row = row.child(
                div()
                    .id(("qa-tier", idx))
                    .flex_1()
                    .min_w_0()
                    .p(px(16.0))
                    .rounded(px(16.0))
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
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(999.0))
                                    .bg(bg_t)
                                    .border_1()
                                    .border_color(border_t)
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(fg)
                                    .child(*label),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(32.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text)
                            .child(format!("{count}")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(div().text_size(px(12.0)).text_color(p.muted).child(format!("{pct}% of tracks")))
                            .child(div().text_size(px(12.0)).text_color(p.muted2).child(*desc)),
                    ),
            );
        }
        grid = grid.child(row);
    }

    // "Worth upgrading" panel: Suspect + Low tracks sorted lowest quality first
    let mut upgrade_indices: Vec<usize> = app
        .library
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| matches!(t.quality_tier, QualityTier::Suspect | QualityTier::Low))
        .map(|(i, _)| i)
        .collect();
    upgrade_indices.sort_by(|&a, &b| {
        let ta = &app.library.tracks[a];
        let tb = &app.library.tracks[b];
        ta.quality_tier
            .rank()
            .cmp(&tb.quality_tier.rank())
            .then_with(|| ta.bitrate_kbps.unwrap_or(0).cmp(&tb.bitrate_kbps.unwrap_or(0)))
    });
    let upgrade_total = upgrade_indices.len();
    let play_upgrade = upgrade_indices.clone();

    let mut upgrade_list = div().flex().flex_col().gap(px(2.0));
    for (pos, &tidx) in upgrade_indices.iter().take(25).enumerate() {
        let Some(track) = app.library.tracks.get(tidx) else {
            continue;
        };
        let title = track.title.clone();
        let sub = format!("{} · {}", track.artist, track.album);
        let spec = match (track.codec.as_deref(), track.bitrate_kbps) {
            (Some(c), Some(br)) if br > 0 => format!("{} · {} kbps", c.to_ascii_uppercase(), br),
            (Some(c), _) => c.to_ascii_uppercase(),
            _ => String::new(),
        };
        let tier = track.quality_tier;
        let q = play_upgrade.clone();
        upgrade_list = upgrade_list.child(
            div()
                .id(("qa-up-row", pos))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .hover(move |s| s.bg(p.surface2))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.play_list(q.clone(), pos, cx);
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(p.text).truncate().child(title))
                        .child(div().text_size(px(12.0)).text_color(p.muted).truncate().child(sub)),
                )
                .child(div().text_size(px(12.0)).text_color(p.muted).child(spec))
                .child(quality_badge(tier, p)),
        );
    }

    let spectral_btn_label = if let Some(ref prog) = app.spectral_progress {
        let done = prog.checked.load(Ordering::Relaxed);
        let tot = prog.total.load(Ordering::Relaxed);
        let sus = prog.suspect.load(Ordering::Relaxed);
        format!("Auditing {done}/{tot} ({sus} suspect)…")
    } else {
        format!("Check {} lossless files", s.lossless_count + s.hires_count)
    };

    div()
        .id("quality-scroll")
        .track_scroll(&app.quality_scroll)
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            if this.quality_smooth.handle_wheel(ev, &this.quality_scroll, window) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(lm.page_px))
        .py(px(lm.page_py))
        .pb(px(if floating_bar { crate::design_tokens::FLOATING_BAR_CLEARANCE } else { crate::design_tokens::SPACE_6 }))
        .flex()
        .flex_col()
        .gap(px(lm.section_gap))
        .child(
            div()
                .p(px(24.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_baseline()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_size(px(18.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.text)
                                        .child("QUALITY"),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(p.muted)
                                        .child(format!("{} tracks", s.total_tracks)),
                                ),
                        )
                        .child(
                            div()
                                .id("run-spectral-audit-btn")
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(12.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.start_spectral_audit(cx)))
                                .child(spectral_btn_label),
                        ),
                )
                .child(grid),
        )
        .when(upgrade_total > 0, |d| {
            let play_btn_q = play_upgrade.clone();
            d.child(
                div()
                    .p(px(24.0))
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
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(p.accent)
                                            .child(format!("Worth upgrading · {upgrade_total}")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(p.muted)
                                            .child("Lossy files and suspect lossless files, lowest quality first."),
                                    ),
                            )
                            .child(
                                div()
                                    .id("qa-play-these-btn")
                                    .px(px(16.0))
                                    .py(px(8.0))
                                    .rounded(px(999.0))
                                    .bg(p.surface2)
                                    .border_1()
                                    .border_color(p.border)
                                    .hover(move |st| st.bg(p.surface3))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.play_list(play_btn_q.clone(), 0, cx);
                                    }))
                                    .child("▶ Play these"),
                            ),
                    )
                    .child(upgrade_list),
            )
        })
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
        .gap(px(12.0))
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
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.0))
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
                                .rounded_b(px(8.0)),
                        )
                        .child(bounds_tracker(slot)),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.muted)
                        .child(EQ_LABELS[band]),
                ),
        );
    }

    let mut preset_bar = div().flex().flex_row().gap(px(8.0)).flex_wrap();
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
    let mut devices_col = div().flex().flex_col().gap(px(8.0));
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
                .py(px(8.0))
                .rounded(px(12.0))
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
                        .text_size(px(13.0))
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
        .track_scroll(&app.engine_scroll)
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            if this.engine_smooth.handle_wheel(ev, &this.engine_scroll, window) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(32.0))
        .py(px(24.0))
        .pb(px(if app.settings.player_bar_surface != "off" { 104.0 } else { 28.0 }))
        .flex()
        .flex_col()
        .gap(px(24.0))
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
                                .text_size(px(24.0))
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
                        .px(px(16.0))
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
                .p(px(16.0))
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
                                .px(px(12.0))
                                .py(px(4.0))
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
                        .gap(px(12.0))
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
                .p(px(16.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(16.0))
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
                .p(px(16.0))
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
                .p(px(16.0))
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
                        .child(section_label("AUDIO OUTPUT DEVICES (CPAL)", p))
                        .child(
                            div()
                                .id("engine-refresh-devices")
                                .px(px(12.0))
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
        .rounded(px(16.0))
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
        .gap(px(16.0))
        .child(
            div()
                .px(px(12.0))
                .py(px(4.0))
                .rounded(px(999.0))
                .bg(p.accent)
                .text_size(px(11.0))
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
                .text_size(px(13.0))
                .text_color(rgba(0xffffffcc))
                .child("Lokal automatically imports your existing Electron lokal.db when present, or scans FLAC, WAV, ALAC, MP3, Opus, and OGG in parallel across all CPU cores."),
        )
        .child(
            div()
                .pt(px(8.0))
                .flex()
                .flex_row()
                .gap(px(12.0))
                .child(
                    div()
                        .id("onboard-pick-folder")
                        .px(px(16.0))
                        .py(px(12.0))
                        .rounded(px(12.0))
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
        .rounded(px(12.0))
        .bg(p.surface2)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(11.0))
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
