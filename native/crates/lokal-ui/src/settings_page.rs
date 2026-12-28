use crate::app::{LokalApp, SettingsTab, TextInputTarget};
use crate::theme::{AccentOverride, ThemeKind, ThemePalette};
use crate::widgets::pill_button;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, rgba,
};
use lokal_core::online::{DownloadFormat, ytdlp_available};
use std::sync::atomic::Ordering;

pub fn render_settings(
    app: &mut LokalApp,
    _window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let p = app.palette();
    let search_q = app.settings_search.trim().to_ascii_lowercase();
    let search_focused = app.input_target == TextInputTarget::SettingsSearch;
    let search_display = if app.settings_search.is_empty() {
        if search_focused {
            "Filter settings across all categories…|".into()
        } else {
            "Search settings (theme, replaygain, boost, pin, lyrics, duplicate, discord…)".into()
        }
    } else if search_focused {
        format!("{}|", app.settings_search)
    } else {
        app.settings_search.clone()
    };

    let mut tab_row = div().flex().flex_row().flex_wrap().gap(px(8.0));
    for (idx, (label, tab)) in SettingsTab::ALL.into_iter().enumerate() {
        let active = search_q.is_empty() && app.settings_tab == tab;
        let icon_svg = match tab {
            SettingsTab::Appearance => crate::icons::DISC,
            SettingsTab::AudioPlayback => crate::icons::SLIDERS,
            SettingsTab::LibraryDownloads => crate::icons::FOLDER,
            SettingsTab::LinkRemote => crate::icons::SMARTPHONE,
            SettingsTab::Addons => crate::icons::TAGS,
            SettingsTab::Integrations => crate::icons::CAST,
            SettingsTab::DataAbout => crate::icons::SETTINGS,
        };
        let short_label = match tab {
            SettingsTab::Appearance => "APPEARANCE",
            SettingsTab::AudioPlayback => "PLAYBACK",
            SettingsTab::LibraryDownloads => "LIBRARY",
            SettingsTab::LinkRemote => "LINK",
            SettingsTab::Addons => "ADDONS",
            SettingsTab::Integrations => "INTEGRATIONS",
            SettingsTab::DataAbout => "DATA",
        };
        let _ = label;
        tab_row = tab_row.child(
            div()
                .id(("set-tab", idx))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(if active { p.accent_dim } else { rgba(0xffffff06) })
                .border_1()
                .border_color(if active { p.accent } else { rgba(0xffffff10) })
                .hover(move |s| {
                    if active {
                        s
                    } else {
                        s.bg(rgba(0xffffff0e))
                    }
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings_search.clear();
                    this.settings_tab = tab;
                    cx.notify();
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(crate::icons::icon(icon_svg, 12.5, if active { p.accent } else { p.muted }))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(if active { FontWeight::BOLD } else { FontWeight::MEDIUM })
                        .text_color(if active { p.accent } else { p.muted })
                        .child(short_label),
                ),
        );
    }

    let body: AnyElement = if !search_q.is_empty() {
        let mut results = div().flex().flex_col().gap(px(16.0));
        let mut matched = 0usize;

        let checks: [(SettingsTab, &str); 7] = [
            (
                SettingsTab::Appearance,
                "appearance theme dark oled midnight warm light ocean forest cyberpunk rose gold deep contrast accent color swatch backdrop greeting compact density telemetry",
            ),
            (
                SettingsTab::AudioPlayback,
                "audio playback output device refresh replaygain volume booster 150 speed crossfade fade autoplay similar sleep timer lyrics word sync offset cache",
            ),
            (
                SettingsTab::LibraryDownloads,
                "library downloads music folder watcher rescan download format flac mp3 opus m4a original minimum track length duration duplicate finder batch lyrics index",
            ),
            (
                SettingsTab::LinkRemote,
                "link remote morneye handoff server device name port pin pairing lan url copy connected devices udp",
            ),
            (
                SettingsTab::Addons,
                "addons eclipse protocol manifest plugin source online stream",
            ),
            (
                SettingsTab::Integrations,
                "integrations discord rich presence paused listenbrainz scrobble token yt-dlp ytdlp external tools m3u m3u8 playlist import",
            ),
            (
                SettingsTab::DataAbout,
                "data about export listening history json backup settings database sqlite stats folder version shortcuts keyboard",
            ),
        ];

        for (tab, keywords) in checks {
            if search_q.split_whitespace().all(|tok| keywords.contains(tok)) {
                matched += 1;
                results = results.child(render_settings_section(app, tab, p, cx));
            }
        }
        if matched == 0 {
            results = results.child(
                div()
                    .p(px(24.0))
                    .rounded(px(16.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child(format!("No settings match \"{}\".", app.settings_search)),
            );
        }
        results.into_any_element()
    } else {
        render_settings_section(app, app.settings_tab, p, cx)
    };

    let main_w: f32 = app.main_content_bounds.get().map(|b| f32::from(b.size.width)).unwrap_or(920.0);
    let lm = crate::design_tokens::LayoutMetrics::for_width(main_w);

    div()
        .id("settings-scroll")
        .track_scroll(&app.settings_scroll)
        .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
            if this.settings_smooth.handle_wheel(ev, &this.settings_scroll, window) {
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
        .items_center()
        .child(
            div()
                .w_full()
                .max_w(px(lm.settings_max_w))
                .flex()
                .flex_col()
                .gap(px(lm.section_gap))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(16.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(16.0))
                                .child(
                                    div()
                                        .text_size(px(18.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.text)
                                        .child("SETTINGS"),
                                )
                                .child(
                                    div()
                                        .id("settings-search-box")
                                        .w(px(260.0))
                                        .h(px(32.0))
                                        .px(px(12.0))
                                        .rounded(px(999.0))
                                        .bg(rgba(0xffffff08))
                                        .border_1()
                                        .border_color(if search_focused { p.accent } else { rgba(0xffffff12) })
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .cursor_text()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.input_target = TextInputTarget::SettingsSearch;
                                                this.text_selected_all = false;
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(12.0))
                                                .text_color(if app.settings_search.is_empty() {
                                                    p.muted
                                                } else {
                                                    p.text
                                                })
                                                .truncate()
                                                .child(search_display),
                                        )
                                        .when(!app.settings_search.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .id("clear-set-search")
                                                    .text_size(px(12.0))
                                                    .text_color(p.muted)
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(|this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.settings_search.clear();
                                                            cx.notify();
                                                        }),
                                                    )
                                                    .child("✕"),
                                            )
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(p.muted)
                                .child("Changes save automatically"),
                        ),
                )
                .child(tab_row)
                .child(body),
        )
        .into_any_element()
}

fn render_settings_section(
    app: &mut LokalApp,
    tab: SettingsTab,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    match tab {
        SettingsTab::Appearance => render_settings_appearance(app, p, cx),
        SettingsTab::AudioPlayback => render_settings_audio(app, p, cx),
        SettingsTab::LibraryDownloads => render_settings_library(app, p, cx),
        SettingsTab::LinkRemote => render_settings_link(app, p, cx),
        SettingsTab::Addons => render_settings_addons(app, p, cx),
        SettingsTab::Integrations => render_settings_integrations(app, p, cx),
        SettingsTab::DataAbout => render_settings_data_about(app, p, cx),
    }
}

fn settings_toggle_pill(
    id: &'static str,
    label: String,
    active: bool,
    p: ThemePalette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(16.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .bg(if active { p.accent_dim } else { p.surface2 })
        .border_1()
        .border_color(if active { p.accent } else { p.border })
        .text_size(px(12.0))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if active { p.accent } else { p.muted })
        .cursor_pointer()
        .child(label)
}

fn render_settings_appearance(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let mut theme_cards = div().flex().flex_row().flex_wrap().gap(px(12.0));
    for (idx, tk) in ThemeKind::ALL.iter().enumerate() {
        let active = app.theme == *tk;
        let tp = tk.palette();
        let tk_copy = *tk;
        theme_cards = theme_cards.child(
            div()
                .id(("theme-card", idx))
                .w(px(172.0))
                .p(px(12.0))
                .rounded(px(12.0))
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
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(4.0))
                        .child(div().w(px(15.0)).h(px(15.0)).rounded_full().bg(tp.accent))
                        .child(div().w(px(15.0)).h(px(15.0)).rounded_full().bg(tp.surface2))
                        .child(div().w(px(15.0)).h(px(15.0)).rounded_full().bg(tp.purple)),
                )
                .child(
                    div()
                        .text_size(px(13.0))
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

    let cur_accent = AccentOverride::from_key(app.settings.accent_override.as_deref());
    let mut accent_row = div().flex().flex_row().flex_wrap().gap(px(8.0));
    for (idx, acc) in AccentOverride::ALL.iter().enumerate() {
        let active = cur_accent == *acc;
        let acc_copy = *acc;
        accent_row = accent_row.child(
            div()
                .id(("accent-swatch", idx))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(999.0))
                .bg(if active { p.accent_dim } else { p.surface2 })
                .border_1()
                .border_color(if active { p.accent } else { p.border })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.accent_override = acc_copy.key().map(str::to_string);
                    this.save_settings();
                    cx.notify();
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(13.0))
                        .h(px(13.0))
                        .rounded_full()
                        .bg(acc.swatch_color()),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(if active {
                            FontWeight::BOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if active { p.text } else { p.muted })
                        .child(acc.label()),
                ),
        );
    }

    let dyn_bg = app.settings.dynamic_backdrop;
    let greeting = app.settings.show_home_greeting;
    let compact = app.settings.compact_density;

    let toggles = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(12.0))
        .child(
            settings_toggle_pill(
                "set-dyn-bg",
                if dyn_bg {
                    "● Dynamic Artwork Backdrop: ON".into()
                } else {
                    "○ Dynamic Artwork Backdrop: OFF".into()
                },
                dyn_bg,
                p,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings.dynamic_backdrop = !this.settings.dynamic_backdrop;
                this.save_settings();
                cx.notify();
            })),
        )
        .child(
            settings_toggle_pill(
                "set-home-greet",
                if greeting {
                    "● Home Greeting: ON".into()
                } else {
                    "○ Home Greeting: OFF".into()
                },
                greeting,
                p,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings.show_home_greeting = !this.settings.show_home_greeting;
                this.save_settings();
                cx.notify();
            })),
        )
        .child(
            settings_toggle_pill(
                "set-compact-dens",
                if compact {
                    "● Compact Density: ON".into()
                } else {
                    "○ Compact Density: OFF".into()
                },
                compact,
                p,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings.compact_density = !this.settings.compact_density;
                this.save_settings();
                cx.notify();
            })),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(settings_card(
            "THEME PALETTE (10 BUILT-IN THEMES)",
            "Instant GPU theme switching persisted to lokal.db.",
            theme_cards.into_any_element(),
            p,
        ))
        .child(settings_card(
            "ACCENT COLOR OVERRIDE",
            "Override the active theme accent across buttons, scrubbers, and spectrum bars.",
            accent_row.into_any_element(),
            p,
        ))
        .child(settings_card(
            "INTERFACE & DENSITY",
            "Customize visual polish, greeting, and row density.",
            toggles.into_any_element(),
            p,
        ))
        .into_any_element()
}

fn render_settings_audio(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let selected_dev = app.audio.selected_device().map(|s| s.to_string());
    let mut dev_col = div().flex().flex_col().gap(px(8.0));
    for (idx, dev) in app.output_devices.iter().enumerate() {
        let active = match &selected_dev {
            Some(sel) => sel == &dev.name,
            None => dev.is_default,
        };
        let dname = dev.name.clone();
        let dname_click = dev.name.clone();
        dev_col = dev_col.child(
            div()
                .id(("set-out-dev", idx))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(if active { p.accent_dim } else { p.surface2 })
                .border_1()
                .border_color(if active { p.accent } else { p.border })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_output_device(Some(dname_click.clone()), cx);
                }))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { p.accent } else { p.text })
                        .child(dname),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(p.muted)
                        .child(if active {
                            "● Active"
                        } else if dev.is_default {
                            "Default"
                        } else {
                            "Select"
                        }),
                ),
        );
    }

    let audio_top = div()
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
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("Output Device"),
                )
                .child(
                    div()
                        .id("set-refresh-outputs")
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3))
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_output_devices(cx)))
                        .child("↻ Refresh Devices"),
                ),
        )
        .child(dev_col)
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(12.0))
                .child(
                    settings_toggle_pill(
                        "set-rg-toggle",
                        if app.settings.replaygain_enabled {
                            "● ReplayGain Normalization: ON".into()
                        } else {
                            "○ ReplayGain Normalization: OFF".into()
                        },
                        app.settings.replaygain_enabled,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_replaygain(cx))),
                )
                .child(
                    settings_toggle_pill(
                        "set-boost-toggle",
                        if app.settings.volume_boost_enabled {
                            "● Volume Booster (up to 150%, soft-limited): ON".into()
                        } else {
                            "○ Volume Booster (150%): OFF".into()
                        },
                        app.settings.volume_boost_enabled,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_volume_boost(cx))),
                )
                .child(
                    settings_toggle_pill(
                        "set-autoplay-toggle",
                        if app.settings.autoplay_similar {
                            "● Autoplay Similar Tracks: ON".into()
                        } else {
                            "○ Autoplay Similar Tracks: OFF".into()
                        },
                        app.settings.autoplay_similar,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.autoplay_similar = !this.settings.autoplay_similar;
                        this.save_settings();
                        cx.notify();
                    })),
                ),
        );

    let speeds: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
    let mut speed_row = div().flex().flex_row().gap(px(8.0));
    for (idx, &sp) in speeds.iter().enumerate() {
        let active = (app.settings.playback_speed - sp).abs() < 0.02;
        speed_row = speed_row.child(
            pill_button(format!("{sp}×"), active, p)
                .id(("set-speed", idx))
                .on_click(cx.listener(move |this, _, _, cx| this.set_playback_speed(sp, cx))),
        );
    }

    let fades: [f32; 5] = [0.0, 2.0, 4.0, 6.0, 8.0];
    let mut fade_row = div().flex().flex_row().gap(px(8.0));
    for (idx, &fd) in fades.iter().enumerate() {
        let active = (app.settings.crossfade_secs - fd).abs() < 0.1;
        let lbl = if fd < 0.1 {
            "Off".into()
        } else {
            format!("{}s", fd as u32)
        };
        fade_row = fade_row.child(
            pill_button(lbl, active, p)
                .id(("set-fade", idx))
                .on_click(cx.listener(move |this, _, _, cx| this.set_crossfade_secs(fd, cx))),
        );
    }

    let sleep_opts: [(Option<u64>, &'static str); 5] = [
        (None, "Off"),
        (Some(15), "15m"),
        (Some(30), "30m"),
        (Some(45), "45m"),
        (Some(60), "60m"),
    ];
    let sleep_rem = app.sleep_timer_remaining_secs();
    let mut sleep_row = div().flex().flex_row().items_center().gap(px(8.0));
    for (idx, (mins, lbl)) in sleep_opts.into_iter().enumerate() {
        let active = match (mins, sleep_rem) {
            (None, None) => true,
            (Some(m), Some(rem)) => rem > (m.saturating_sub(15)) * 60 && rem <= m * 60,
            _ => false,
        };
        sleep_row = sleep_row.child(
            pill_button(lbl, active, p)
                .id(("set-sleep", idx))
                .on_click(cx.listener(move |this, _, _, cx| this.set_sleep_timer(mins, cx))),
        );
    }
    if let Some(rem) = sleep_rem {
        sleep_row = sleep_row.child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(p.accent)
                .child(format!("⏾ {}:{:02} left", rem / 60, rem % 60)),
        );
    }

    let playback_body = div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("Playback Speed"),
                )
                .child(speed_row),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("Crossfade / Transition Envelope"),
                )
                .child(fade_row),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("Sleep Timer"),
                )
                .child(sleep_row),
        );

    let offset_ms = app.settings.lyrics_offset_ms;
    let lyrics_body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(12.0))
                .child(
                    settings_toggle_pill(
                        "set-word-sync",
                        if app.settings.word_by_word_lyrics {
                            "● Word-by-Word Lyrics Sync: ON".into()
                        } else {
                            "○ Word-by-Word Lyrics Sync: OFF".into()
                        },
                        app.settings.word_by_word_lyrics,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.word_by_word_lyrics = !this.settings.word_by_word_lyrics;
                        this.save_settings();
                        cx.notify();
                    })),
                )
                .child(
                    settings_toggle_pill(
                        "set-auto-lyrics",
                        if app.settings.auto_fetch_lyrics {
                            "● Auto-Fetch Online Lyrics: ON".into()
                        } else {
                            "○ Auto-Fetch Online Lyrics: OFF".into()
                        },
                        app.settings.auto_fetch_lyrics,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.auto_fetch_lyrics = !this.settings.auto_fetch_lyrics;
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
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child("Lyrics Timing Offset:"),
                        )
                        .child(
                            pill_button("-250ms", false, p)
                                .id("set-lyr-minus")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.adjust_lyrics_offset(-250, cx)
                                })),
                        )
                        .child(
                            pill_button(
                                if offset_ms == 0 {
                                    "0 ms".into()
                                } else {
                                    format!("{offset_ms:+} ms")
                                },
                                offset_ms != 0,
                                p,
                            )
                            .id("set-lyr-zero")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.reset_lyrics_offset(cx)
                            })),
                        )
                        .child(
                            pill_button("+250ms", false, p)
                                .id("set-lyr-plus")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.adjust_lyrics_offset(250, cx)
                                })),
                        ),
                )
                .child(
                    div()
                        .id("set-clear-lyrics-cache")
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.red)
                        .text_size(px(12.0))
                        .text_color(p.red)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.clear_lyrics_cache(cx)))
                        .child("Clear Lyrics Cache"),
                ),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(settings_card(
            "AUDIO OUTPUT & SIGNAL PROCESSING",
            "Output device selection is remembered on startup. ReplayGain reads track/album gain tags.",
            audio_top.into_any_element(),
            p,
        ))
        .child(settings_card(
            "PLAYBACK CONTROLS & SLEEP TIMER",
            "Playback speed, crossfade envelopes, and automatic sleep pause.",
            playback_body.into_any_element(),
            p,
        ))
        .child(settings_card(
            "LYRICS ENGINE",
            "Fine-tune word-by-word highlighting, timing offset, and SQLite lyrics cache.",
            lyrics_body.into_any_element(),
            p,
        ))
        .into_any_element()
}

fn render_settings_library(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let mut folders_col = div().flex().flex_col().gap(px(8.0));
    for (idx, f) in app.music_folders.iter().enumerate() {
        folders_col = folders_col.child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(12.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(p.text)
                        .child(f.to_string_lossy().into_owned()),
                )
                .child(
                    div()
                        .id(("rm-folder", idx))
                        .text_size(px(12.0))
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
    let folder_actions = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(folders_col)
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(12.0))
                .child(
                    div()
                        .id("set-add-folder")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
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
                        .px(px(16.0))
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
                        .child("↻ Rescan All"),
                )
                .child(
                    settings_toggle_pill(
                        "set-toggle-watch",
                        if watcher_on {
                            "● Live Folder Watcher: ON".into()
                        } else {
                            "○ Live Folder Watcher: OFF".into()
                        },
                        watcher_on,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.watch_folders = !this.settings.watch_folders;
                        if this.settings.watch_folders {
                            this.watcher.watch_folders(&this.music_folders);
                        } else {
                            this.watcher.watch_folders(&[]);
                        }
                        this.save_settings();
                        cx.notify();
                    })),
                ),
        );

    let dl_dir_label = app
        .settings
        .download_folder
        .clone()
        .unwrap_or_else(|| "Default (first music folder)".into());
    let mut fmt_pills = div().flex().flex_row().flex_wrap().gap(px(8.0));
    for fmt in DownloadFormat::ALL {
        let active = app.settings.download_format == fmt;
        fmt_pills = fmt_pills.child(
            pill_button(fmt.label(), active, p)
                .id(("set-dl-fmt", fmt as usize))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.download_format = fmt;
                    this.save_settings();
                    cx.notify();
                })),
        );
    }

    let min_lens: [u32; 4] = [0, 15, 30, 60];
    let mut min_len_row = div().flex().flex_row().gap(px(8.0));
    for (idx, &secs) in min_lens.iter().enumerate() {
        let active = app.settings.min_track_duration_secs == secs;
        let lbl = if secs == 0 {
            "All (0s)".into()
        } else {
            format!("{secs}s+")
        };
        min_len_row = min_len_row.child(
            pill_button(lbl, active, p)
                .id(("set-min-len", idx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.min_track_duration_secs = secs;
                    this.save_settings();
                    this.recompute_filtered_tracks();
                    cx.notify();
                })),
        );
    }

    let dl_and_filter = div()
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
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(12.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .truncate()
                        .child(format!("Download Folder: {dl_dir_label}")),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("set-pick-dl-dir")
                                .px(px(12.0))
                                .py(px(4.0))
                                .rounded(px(8.0))
                                .bg(p.accent)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.pick_download_folder(cx)))
                                .child("Choose Folder"),
                        )
                        .when(app.settings.download_folder.is_some(), |d| {
                            d.child(
                                div()
                                    .id("set-reset-dl-dir")
                                    .px(px(12.0))
                                    .py(px(4.0))
                                    .rounded(px(8.0))
                                    .bg(p.surface3)
                                    .text_size(px(11.0))
                                    .text_color(p.muted)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.reset_download_folder(cx)
                                    }))
                                    .child("Reset"),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("Download Audio Format"),
                )
                .child(fmt_pills),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("Minimum Track Length Filter (Library View)"),
                )
                .child(min_len_row),
        );

    let batch_label = if let Some(ref prog) = app.batch_lyrics_progress {
        let done = prog.checked.load(Ordering::Relaxed);
        let tot = prog.total.load(Ordering::Relaxed);
        let found = prog.fetched.load(Ordering::Relaxed);
        format!("Indexing Lyrics {done}/{tot} ({found} found)…")
    } else {
        "♪ 1. Scan Missing Lyrics".to_string()
    };
    let canvas_label = if let Some(ref prog) = app.batch_canvas_progress {
        let done = prog.checked.load(Ordering::Relaxed);
        let tot = prog.total.load(Ordering::Relaxed);
        let found = prog.found.load(Ordering::Relaxed);
        format!("Scanning Canvases {done}/{tot} ({found} found)…")
    } else {
        "◈ 2. Scan Spotify Canvases".to_string()
    };
    let video_label = if let Some(ref prog) = app.batch_video_progress {
        let done = prog.checked.load(Ordering::Relaxed);
        let tot = prog.total.load(Ordering::Relaxed);
        let found = prog.found.load(Ordering::Relaxed);
        format!("Scanning Videos {done}/{tot} ({found} found)…")
    } else {
        "▸ 3. Scan Music Videos".to_string()
    };

    let mut tools_body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(12.0))
                .child(
                    div()
                        .id("set-dup-scan")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.accent)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.scan_duplicates(cx)))
                        .child("◈ Find Duplicate Tracks"),
                )
                .child(
                    div()
                        .id("set-batch-lyrics")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3))
                        .on_click(cx.listener(|this, _, _, cx| this.start_batch_lyrics_index(cx)))
                        .child(batch_label),
                )
                .child(
                    div()
                        .id("set-batch-canvas")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3))
                        .on_click(cx.listener(|this, _, _, cx| this.start_batch_canvas_scan(cx)))
                        .child(canvas_label),
                )
                .child(
                    div()
                        .id("set-batch-video")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3))
                        .on_click(cx.listener(|this, _, _, cx| this.start_batch_video_scan(cx)))
                        .child(video_label),
                ),
        );

    if app.duplicate_scan_ran {
        if app.duplicate_groups.is_empty() {
            tools_body = tools_body.child(
                div()
                    .text_size(px(12.0))
                    .text_color(p.green)
                    .child("✓ Zero duplicate tracks detected."),
            );
        } else {
            let mut dup_list = div().flex().flex_col().gap(px(4.0)).child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.orange)
                    .child(format!(
                        "Found {} duplicate group(s):",
                        app.duplicate_groups.len()
                    )),
            );
            for grp in app.duplicate_groups.iter().take(12) {
                dup_list = dup_list.child(
                    div()
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .flex()
                        .flex_row()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(p.text)
                                .child(format!("{} — {}", grp.title, grp.artist)),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.orange)
                                .child(format!("×{}", grp.count)),
                        ),
                );
            }
            tools_body = tools_body.child(dup_list);
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(settings_card(
            "MUSIC FOLDERS & LIVE WATCHER",
            "Drop new audio files into watched folders for automatic background indexing.",
            folder_actions.into_any_element(),
            p,
        ))
        .child(settings_card(
            "DOWNLOADS & LIBRARY FILTERS",
            "Choose where downloaded songs are saved, preferred format, and short-clip filtering.",
            dl_and_filter.into_any_element(),
            p,
        ))
        .child(settings_card(
            "LIBRARY MAINTENANCE TOOLS",
            "Detect duplicate tracks (exact title + artist) and pre-cache synced lyrics in the background.",
            tools_body.into_any_element(),
            p,
        ))
        .into_any_element()
}

fn render_settings_link(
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
    let copy_url = remote_url.clone();
    let editing_name = app.input_target == TextInputTarget::RemoteDeviceName;
    let name_display = if editing_name {
        format!("{}|", app.settings.remote_device_name)
    } else {
        app.settings.remote_device_name.clone()
    };
    let connected = app
        .remote_server
        .as_ref()
        .map(|s| s.connected_devices())
        .unwrap_or_default();
    let paired = app
        .remote_server
        .as_ref()
        .map(|s| s.paired_devices())
        .unwrap_or_default();
    let active_pairing = app.remote_server.as_ref().and_then(|s| s.active_pairing());
    let ports: [u16; 4] = [3421, 47831, 8080, 8890];
    let mut port_row = div().flex().flex_row().gap(px(8.0));
    for (idx, &pt) in ports.iter().enumerate() {
        let active = app.settings.remote_port == pt;
        port_row = port_row.child(
            pill_button(format!(":{pt}"), active, p)
                .id(("set-rport", idx))
                .on_click(cx.listener(move |this, _, _, cx| this.set_remote_port(pt, cx))),
        );
    }

    let mut paired_list = div().flex().flex_col().gap(px(8.0));
    if paired.is_empty() {
        paired_list = paired_list.child(
            div()
                .text_size(px(12.0))
                .text_color(p.muted)
                .child("No paired mobile devices yet. Generate a 6-digit code above to pair Lokal Mobile."),
        );
    } else {
        for (idx, dev) in paired.iter().enumerate() {
            if dev.revoked {
                continue;
            }
            let dev_id = dev.id.clone();
            let status_txt = if dev.connected { "● Live WS" } else { "○ Paired" };
            let status_col = if dev.connected { p.green } else { p.muted };
            paired_list = paired_list.child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(p.surface2)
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
                            .text_color(p.text)
                            .truncate()
                            .child(dev.name.clone()),
                    )
                    .child(div().text_size(px(11.0)).text_color(status_col).child(status_txt))
                    .child(
                        div()
                            .id(("set-revoke-dev", idx))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
                            .bg(p.surface3)
                            .text_size(px(11.0))
                            .text_color(p.red)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.revoke_linked_device(dev_id.clone(), cx);
                            }))
                            .child("Revoke"),
                    ),
            );
        }
    }

    let mut conn_list = div().flex().flex_col().gap(px(8.0));
    if connected.is_empty() {
        conn_list = conn_list.child(
            div()
                .text_size(px(12.0))
                .text_color(p.muted)
                .child("No connected devices yet. Open the LAN URL on a phone browser or Lokal Mobile."),
        );
    } else {
        for dev in &connected {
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
                            .child(format!("📱 {} ({})", dev.name, dev.platform)),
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

    let content = div()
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
                        .id("set-link-toggle")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(999.0))
                        .bg(if remote_on { p.accent } else { p.surface2 })
                        .border_1()
                        .border_color(if remote_on { p.accent } else { p.border })
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if remote_on { p.accent_fg } else { p.text })
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_remote_server(cx)))
                        .child(if remote_on {
                            "● Lokal Link v2 Server: ON"
                        } else {
                            "○ Start Lokal Link v2 Server"
                        }),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .child("mDNS _lokal._tcp.local · WebSocket /api/remote/ws · Mobile Pairing & Handoff"),
                ),
        )
        .child(
            div()
                .px(px(16.0))
                .py(px(12.0))
                .rounded(px(12.0))
                .bg(p.surface2)
                .border_1()
                .border_color(if remote_on { p.accent } else { p.border })
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if remote_on { p.accent } else { p.muted })
                        .child(remote_url),
                )
                .when(remote_on, |d| {
                    d.child(
                        div()
                            .id("set-copy-lan-url")
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
                            .bg(p.surface3)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_to_clipboard(
                                    copy_url.clone(),
                                    "Copied Lokal Link URL to clipboard",
                                    cx,
                                );
                            }))
                            .child("Copy URL"),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .w(px(112.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("Device Name"),
                )
                .child(
                    div()
                        .id("set-dev-name-input")
                        .flex_1()
                        .h(px(34.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if editing_name { p.accent } else { p.border })
                        .flex()
                        .items_center()
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.input_target = TextInputTarget::RemoteDeviceName;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
                        .child(div().text_size(px(12.0)).text_color(p.text).child(name_display)),
                )
                .child(
                    div()
                        .id("set-dev-name-save")
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.input_target = TextInputTarget::None;
                            this.save_settings();
                            this.sync_remote_config();
                            this.toast("Device name saved");
                            cx.notify();
                        }))
                        .child("Save"),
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
                        .w(px(112.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child("Server Port"),
                )
                .child(port_row),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(12.0))
                .child(
                    settings_toggle_pill(
                        "set-pin-toggle",
                        if app.settings.remote_require_pin {
                            "● Require 6-Digit Pairing PIN: ON".into()
                        } else {
                            "○ Require 6-Digit Pairing PIN: OFF".into()
                        },
                        app.settings.remote_require_pin,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.remote_require_pin = !this.settings.remote_require_pin;
                        this.save_settings();
                        this.sync_remote_config();
                        cx.notify();
                    })),
                )
                .when(app.settings.remote_require_pin, |d| {
                    d.child(
                        div()
                            .px(px(12.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(p.surface2)
                            .border_1()
                            .border_color(p.accent)
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.accent)
                            .child(format!("PIN: {}", app.settings.remote_pin)),
                    )
                    .child(
                        div()
                            .id("set-regen-pin")
                            .px(px(12.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(p.surface2)
                            .border_1()
                            .border_color(p.border)
                            .text_size(px(12.0))
                            .text_color(p.text)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.regenerate_remote_pin(cx)))
                            .child("↻ New PIN"),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted)
                        .child(format!("PAIRED DEVICES ({})", paired.iter().filter(|d| !d.revoked).count())),
                )
                .child(paired_list)
                .when(remote_on, |d| {
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|t| t.as_millis() as u64)
                        .unwrap_or(0);
                    d.child(
                        div()
                            .p(px(12.0))
                            .rounded(px(12.0))
                            .bg(p.surface2)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child("Pair Mobile Device (Lokal Link v2)"),
                                    )
                                    .child(
                                        div()
                                            .id("set-gen-pair-code")
                                            .px(px(12.0))
                                            .py(px(4.0))
                                            .rounded(px(8.0))
                                            .bg(p.accent)
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(p.accent_fg)
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.generate_link_pairing(cx);
                                            }))
                                            .child("Generate 6-Digit Pairing Code"),
                                    ),
                            )
                            .when_some(active_pairing, |card, pr| {
                                let rem_s = pr.expires_at_ms.saturating_sub(now_ms) / 1000;
                                let copy_uri = pr.uri.clone();
                                card.child(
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
                                                        .text_size(px(24.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(p.accent)
                                                        .child(pr.code),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .text_color(p.muted)
                                                        .child(format!("Expires in {rem_s}s")),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("set-copy-pair-uri")
                                                .px(px(12.0))
                                                .py(px(4.0))
                                                .rounded(px(8.0))
                                                .bg(p.surface3)
                                                .text_size(px(12.0))
                                                .text_color(p.text)
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.copy_to_clipboard(
                                                        copy_uri.clone(),
                                                        "Copied lokal://pair URI",
                                                        cx,
                                                    );
                                                }))
                                                .child("Copy Pairing URI"),
                                        ),
                                )
                            }),
                    )
                })
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted)
                        .child(format!("CONNECTED BROWSER SESSIONS ({})", connected.len())),
                )
                .child(conn_list),
        );

    settings_card(
        "LOKAL LINK v2 — MULTI-DEVICE REMOTE & HANDOFF",
        "Morneye-style mobile PWA remote with 60fps SSE scrubber, synced lyrics, queue control, and 1-tap audio handoff.",
        content.into_any_element(),
        p,
    )
}

fn render_settings_addons(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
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
                    .py(px(8.0))
                    .rounded(px(12.0))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(p.border)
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
                            .text_size(px(12.0))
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
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if input_focused { p.accent } else { p.border })
                        .flex()
                        .items_center()
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.input_target = TextInputTarget::AddonManifestUrl;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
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
                        .rounded(px(8.0))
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

    let mut morneye_list = div().flex().flex_col().gap(px(8.0));
    if app.settings.morneye_addons.is_empty() {
        morneye_list = morneye_list.child(
            div()
                .text_size(px(12.0))
                .text_color(p.muted)
                .child("No Morneye .sflx addons installed yet."),
        );
    } else {
        for (mi, m) in app.settings.morneye_addons.iter().enumerate() {
            morneye_list = morneye_list.child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("{} (v{})", m.name, m.version)))
                            .child(div().text_size(px(11.0)).text_color(p.muted).child(m.script_path.clone())),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .child(
                                pill_button(if m.enabled { "ON" } else { "OFF" }, m.enabled, p)
                                    .id(("morneye-tog", mi))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(item) = this.settings.morneye_addons.get_mut(mi) {
                                            item.enabled = !item.enabled;
                                            this.save_settings();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .id(("morneye-rm", mi))
                                    .text_size(px(12.0))
                                    .text_color(p.red)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if mi < this.settings.morneye_addons.len() {
                                            this.settings.morneye_addons.remove(mi);
                                            this.save_settings();
                                            cx.notify();
                                        }
                                    }))
                                    .child("Remove"),
                            ),
                    ),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(settings_card(
            "ECLIPSE / LOKAL PROTOCOL ADDONS",
            "Add compatible online source manifests (/manifest.json, /search, /stream) to search and stream from the Online page.",
            content.into_any_element(),
            p,
        ))
        .child(settings_card(
            "MORNEYE QUICKJS (.SFLX) ADDONS",
            "Sandboxed QuickJS runtime with AES/Blowfish host crypto support matching Electron.",
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .child(
                            div()
                                .id("pick-morneye-btn")
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.pick_morneye_addon(cx)))
                                .child("+ Install .sflx / .json Addon"),
                        ),
                )
                .child(morneye_list)
                .into_any_element(),
            p,
        ))
        .into_any_element()
}

fn render_settings_integrations(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let lb_on = app.settings.listenbrainz_enabled;
    let discord_on = app.settings.discord_rpc_enabled;
    let hide_paused = app.settings.discord_hide_when_paused;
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
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .id("discord-rpc-toggle")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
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
                    settings_toggle_pill(
                        "discord-hide-paused",
                        if hide_paused {
                            "● Hide When Paused: ON".into()
                        } else {
                            "○ Hide When Paused: OFF".into()
                        },
                        hide_paused,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.discord_hide_when_paused =
                            !this.settings.discord_hide_when_paused;
                        this.save_settings();
                        this.sync_discord();
                        cx.notify();
                    })),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(if discord_connected { p.green } else { p.muted })
                        .child(if !discord_on {
                            "Local Discord IPC (opt-in)"
                        } else if discord_connected {
                            "● Connected to Discord IPC"
                        } else {
                            "Waiting for Discord client…"
                        }),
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
                        .id("lb-toggle-btn")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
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
                        .child(if lb_on {
                            "ListenBrainz: ON"
                        } else {
                            "ListenBrainz: OFF"
                        }),
                )
                .child(
                    div()
                        .id("lb-token-box")
                        .flex_1()
                        .h(px(36.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if editing_tok { p.accent } else { p.border })
                        .flex()
                        .items_center()
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.input_target = TextInputTarget::ListenBrainzToken;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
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
                .pt(px(4.0))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if app.ytdlp_installed { p.green } else { p.border })
                        .text_size(px(12.0))
                        .text_color(if app.ytdlp_installed { p.green } else { p.muted })
                        .child(if app.ytdlp_installed {
                            "● External Tool yt-dlp: Detected on PATH"
                        } else {
                            "○ External Tool yt-dlp: Not found on PATH"
                        }),
                )
                .child(
                    div()
                        .id("set-recheck-ytdlp")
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
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ytdlp_installed = ytdlp_available();
                            this.toast(if this.ytdlp_installed {
                                "yt-dlp detected and ready"
                            } else {
                                "yt-dlp not found on PATH"
                            });
                            cx.notify();
                        }))
                        .child("↻ Re-check yt-dlp"),
                )
                .child(
                    div()
                        .id("set-import-m3u")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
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

    let accounts_card = settings_card(
        "DISCOVERY ACCOUNTS & EXTENDED SOURCES (OPT-IN)",
        "Stored locally in lokal.db only. Click any field, paste/type, then press Enter to save.",
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(cred_input_row("ListenBrainz User", &app.settings.listenbrainz_username, false, TextInputTarget::ListenBrainzUser, app.input_target, p, cx))
            .child(cred_input_row("Last.fm Username", &app.settings.lastfm_username, false, TextInputTarget::LastFmUser, app.input_target, p, cx))
            .child(cred_input_row("Last.fm API Key", &app.settings.lastfm_api_key, true, TextInputTarget::LastFmKey, app.input_target, p, cx))
            .child(cred_input_row("Spotify sp_dc", &app.settings.spotify_sp_dc, true, TextInputTarget::SpotifyCookie, app.input_target, p, cx))
            .child(cred_input_row("YouTube Cookies", &app.settings.ytm_cookies, true, TextInputTarget::YtmCookies, app.input_target, p, cx))
            .child(cred_input_row("slskd URL", &app.settings.slskd_url, false, TextInputTarget::SlskdUrl, app.input_target, p, cx))
            .child(cred_input_row("slskd API Key", &app.settings.slskd_api_key, true, TextInputTarget::SlskdKey, app.input_target, p, cx))
            .child(cred_input_row("Kouzu API Key", &app.settings.kouzu_api_key, true, TextInputTarget::KouzuKey, app.input_target, p, cx))
            .child(cred_input_row("Monochrome URL", &app.settings.monochrome_base_url, false, TextInputTarget::MonochromeUrl, app.input_target, p, cx))
            .child(
                div()
                    .pt(px(4.0))
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        pill_button("Test Soulseek (slskd)", false, p)
                            .id("set-test-slskd")
                            .on_click(cx.listener(|this, _, _, cx| this.test_soulseek_connection(cx))),
                    ),
            )
            .into_any_element(),
        p,
    );

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(settings_card(
            "OPT-IN INTEGRATIONS & EXTERNAL TOOLS",
            "Online scrobbling and Discord Rich Presence are strictly opt-in and never transmit data unless enabled.",
            content.into_any_element(),
            p,
        ))
        .child(accounts_card)
        .into_any_element()
}

fn render_settings_data_about(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let cached_lyrics = app.db.get_cached_lyrics_count();
    let data_body = div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(12.0))
                .child(
                    div()
                        .id("set-export-hist")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.accent)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent_fg)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.export_history_json(cx)))
                        .child("↑ Export Listening History JSON"),
                )
                .child(
                    div()
                        .id("set-backup-cfg")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3))
                        .on_click(cx.listener(|this, _, _, cx| this.backup_settings_json(cx)))
                        .child("↑ Backup Settings JSON"),
                )
                .child(
                    div()
                        .id("set-open-db-dir")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(12.0))
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface3))
                        .on_click(cx.listener(|this, _, _, cx| this.open_db_folder(cx)))
                        .child("📁 Open DB Folder"),
                ),
        )
        .child(
            div()
                .p(px(12.0))
                .rounded(px(12.0))
                .bg(p.surface2)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child(format!("Lokal Rust {}", env!("CARGO_PKG_VERSION"))),
                )
                .child(div().text_size(px(12.0)).text_color(p.text).child(format!(
                    "{} tracks · {} albums · {} artists · {} playlists · {} cached lyrics",
                    app.library.stats.total_tracks,
                    app.library.stats.total_albums,
                    app.library.stats.total_artists,
                    app.playlists.len(),
                    cached_lyrics
                )))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(p.muted)
                        .child(format!("SQLite DB: {}", app.telemetry.db_path_display)),
                ),
        );

    let rows = [
        ("Space", "Play / Pause"),
        ("/ or Ctrl+K", "Focus Search"),
        ("Ctrl+,", "Open Settings"),
        ("Ctrl+A", "Select All in Active Text Input"),
        ("Left / Right", "Seek −5s / +5s"),
        ("Shift + Left / Right", "Previous / Next Track"),
        ("Up / Down (or Wheel)", "Volume ±5% (Scroll wheel on volume bar)"),
        ("M", "Mute / Unmute"),
        ("F", "Fullscreen Player"),
        ("L", "Fullscreen Word-Synced Lyrics"),
        ("V", "Fullscreen Live FFT Visualizer"),
        ("I", "Toggle Right Inspector Panel"),
        ("S / R", "Toggle Shuffle / Cycle Repeat"),
        ("Right-Click Track", "Track Context Menu (Play Next, Edit Tags, Reveal…)"),
        ("Esc", "Close Fullscreen / Dismiss Overlays"),
    ];
    let mut shortcuts_col = div().flex().flex_col().gap(px(4.0));
    for (k, desc) in rows {
        shortcuts_col = shortcuts_col.child(
            div()
                .py(px(4.0))
                .border_b_1()
                .border_color(p.border)
                .flex()
                .flex_row()
                .justify_between()
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(8.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent)
                        .child(k),
                )
                .child(div().text_size(px(12.0)).text_color(p.text).child(desc)),
        );
    }

    let mut backups_col = div().flex().flex_col().gap(px(8.0));
    if app.db_backups.is_empty() {
        backups_col = backups_col.child(
            div().text_size(px(12.0)).text_color(p.muted).child("No database snapshots created yet."),
        );
    } else {
        for (bi, (bp, size)) in app.db_backups.iter().take(6).enumerate() {
            let fname = bp.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let mb = *size as f64 / (1024.0 * 1024.0);
            let confirming = app.confirm_restore_backup.as_deref() == Some(bp.as_path());
            let bp_clone = bp.clone();
            backups_col = backups_col.child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(p.surface2)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(12.0)).text_color(p.text).child(format!("{fname}  ({mb:.2} MiB)")))
                    .child(
                        div()
                            .id(("restore-bk", bi))
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
                            .bg(if confirming { p.red } else { p.surface3 })
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if confirming { gpui::rgb(0xffffff) } else { p.text })
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if confirming {
                                    this.restore_db_backup(bp_clone.clone(), cx);
                                } else {
                                    this.confirm_restore_backup = Some(bp_clone.clone());
                                    cx.notify();
                                }
                            }))
                            .child(if confirming { "Confirm Restore?" } else { "Restore" }),
                    ),
            );
        }
    }

    let backup_card = settings_card(
        "SQLITE DATABASE SNAPSHOTS & RESTORE",
        "Create timestamped backups of lokal.db inside <data_dir>/backups/ and restore safely.",
        div()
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
                            .id("set-create-backup")
                            .px(px(16.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(p.accent)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.accent_fg)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.create_db_backup_now(cx)))
                            .child("+ Create Backup Now"),
                    )
                    .child(
                        div()
                            .id("set-prune-backups")
                            .px(px(16.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(p.surface2)
                            .border_1()
                            .border_color(p.border)
                            .text_size(px(12.0))
                            .text_color(p.text)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.prune_db_backups(cx)))
                            .child("Prune (Keep Latest 3)"),
                    ),
            )
            .child(backups_col)
            .into_any_element(),
        p,
    );

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(settings_card(
            "DATA BACKUP & ABOUT LOKAL RUST",
            "Export listening history, back up settings, or inspect your shared WAL SQLite database.",
            data_body.into_any_element(),
            p,
        ))
        .child(backup_card)
        .child(settings_card(
            "KEYBOARD SHORTCUTS",
            "Works globally whenever a text field is not focused.",
            shortcuts_col.into_any_element(),
            p,
        ))
        .into_any_element()
}

fn cred_input_row(
    label: &'static str,
    value: &str,
    secret: bool,
    target: TextInputTarget,
    active_target: TextInputTarget,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let focused = active_target == target;
    let display = if focused {
        format!("{value}|")
    } else if value.is_empty() {
        "Click to set…".to_string()
    } else if secret {
        format!("Saved ({} chars)", value.len())
    } else {
        value.to_string()
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .w(px(140.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(label),
        )
        .child(
            div()
                .id(("cred-row", target as usize))
                .flex_1()
                .h(px(32.0))
                .px(px(12.0))
                .rounded(px(8.0))
                .bg(p.surface2)
                .border_1()
                .border_color(if focused { p.accent } else { p.border })
                .flex()
                .items_center()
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
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(if value.is_empty() && !focused { p.muted } else { p.text })
                        .truncate()
                        .child(display),
                ),
        )
        .into_any_element()
}

fn settings_card(
    title: &'static str,
    subtitle: &'static str,
    body: AnyElement,
    p: ThemePalette,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .px(px(2.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::BOLD)
                .text_color(p.muted2)
                .child(title),
        )
        .child(
            div()
                .p(px(16.0))
                .rounded(px(12.0))
                .bg(rgba(0xffffff06))
                .border_1()
                .border_color(rgba(0xffffff10))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .when(!subtitle.is_empty(), |d| {
                    d.child(div().text_size(px(12.0)).text_color(p.muted).child(subtitle))
                })
                .child(body),
        )
        .into_any_element()
}
