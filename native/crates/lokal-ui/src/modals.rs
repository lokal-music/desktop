//! Core Electron-parity modals & popovers: Audio Pipeline inspector, AutoEQ 466+ picker,
//! and TitleBar Downloads popover.

use crate::app::{LokalApp, NavPage, TextInputTarget};
use crate::theme::ThemePalette;
use crate::widgets::{eq_response_curve, pill_button};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgba,
};
use lokal_core::autoeq::{evaluate_curve_db, find_profile, search_profiles};
use lokal_core::online::DownloadStatus;

pub fn render_pipeline_modal(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let pipe = &app.snapshot.pipeline;
    let autoeq_label = app
        .settings
        .autoeq_profile_id
        .as_deref()
        .and_then(find_profile)
        .map(|pr| pr.display_name())
        .unwrap_or_else(|| "Off".into());
    let verdict = pipe.path_verdict();
    let is_direct = verdict.contains("DIRECT");

    let row = |label: &'static str, value: String, accent: bool| {
        div()
            .py(px(8.0))
            .border_b_1()
            .border_color(p.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(div().text_size(px(12.0)).text_color(p.muted).child(label))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if accent { p.accent } else { p.text })
                    .child(value),
            )
    };

    div()
        .id("pipeline-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x000000aa))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.show_pipeline_modal = false;
                cx.notify();
            }),
        )
        .child(
            div()
                .id("pipeline-modal-card")
                .w(px(460.0))
                .p(px(24.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border2)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                                .text_color(p.text)
                                .child("Audio Signal Path"),
                        )
                        .child(
                            div()
                                .id("close-pipeline-modal")
                                .w(px(26.0))
                                .h(px(26.0))
                                .rounded_full()
                                .bg(p.surface2)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.0))
                                .text_color(p.muted)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_pipeline_modal = false;
                                    cx.notify();
                                }))
                                .child("✕"),
                        ),
                )
                .child(
                    div()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(12.0))
                        .bg(if is_direct { p.accent_dim } else { p.surface2 })
                        .border_1()
                        .border_color(if is_direct { p.accent } else { p.border })
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if is_direct { p.accent } else { p.text })
                        .child(verdict),
                )
                .child(row("Source Codec", pipe.source_codec.clone(), false))
                .child(row(
                    "Source Format",
                    if pipe.source_sample_rate > 0 {
                        format!(
                            "{} Hz · {} ch{}",
                            pipe.source_sample_rate,
                            pipe.source_channels,
                            pipe.source_bit_depth
                                .map(|b| format!(" · {b}-bit"))
                                .unwrap_or_default()
                        )
                    } else {
                        "—".into()
                    },
                    false,
                ))
                .child(row("Output Device", pipe.device_name.clone(), false))
                .child(row(
                    "Output Rate",
                    format!("{} Hz · {} ch", pipe.output_sample_rate, pipe.output_channels),
                    pipe.resampled,
                ))
                .child(row(
                    "10-Band EQ",
                    if app.eq_enabled { "Active (DSP)" } else { "Bypassed" }.into(),
                    app.eq_enabled,
                ))
                .child(row("AutoEQ Headphone", autoeq_label, app.settings.autoeq_profile_id.is_some()))
                .child(row(
                    "ReplayGain",
                    if app.settings.replaygain_enabled { "Active" } else { "Off" }.into(),
                    app.settings.replaygain_enabled,
                ))
                .child(row(
                    "Volume Scaling",
                    if pipe.volume_attenuated {
                        format!("{}% (Gain scaled)", (app.snapshot.volume * 100.0).round() as u32)
                    } else {
                        "100% (Unity)".into()
                    },
                    pipe.volume_attenuated,
                ))
                .child(row("Ring Buffer", format!("{}%", pipe.buffer_fill_pct), false))
                .child(
                    div()
                        .pt(px(8.0))
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            pill_button("Open EQ & AutoEQ", false, p)
                                .id("pipe-open-autoeq")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_pipeline_modal = false;
                                    this.show_autoeq_modal = true;
                                    cx.notify();
                                })),
                        )
                        .child(
                            pill_button("Engine Settings", false, p)
                                .id("pipe-open-eqpage")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_pipeline_modal = false;
                                    this.navigate(NavPage::EngineEq, cx);
                                })),
                        ),
                ),
        )
        .into_any_element()
}

pub fn render_autoeq_modal(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let active_id = app.settings.autoeq_profile_id.clone();
    let active_prof = active_id.as_deref().and_then(find_profile);
    let results = search_profiles(&app.autoeq_search, 32);

    // 48 log-spaced frequency points 20Hz..20kHz for live frequency response curve
    let freqs: Vec<f64> = (0..48)
        .map(|i| 20.0 * (1000.0_f64).powf(i as f64 / 47.0))
        .collect();
    let curve = match active_prof {
        Some(prof) => evaluate_curve_db(prof.preamp_db, &prof.bands, &freqs, 48_000.0),
        None => vec![0.0; freqs.len()],
    };

    let search_focused = app.input_target == TextInputTarget::AutoEqSearch;
    let search_label = if app.autoeq_search.is_empty() {
        if search_focused {
            "Search 466 headphones… (HD600, AirPods, WH-1000XM5, Moondrop…)|".into()
        } else {
            "Search 466 headphones (HD600, AirPods, Sony, Moondrop…)".into()
        }
    } else if search_focused {
        format!("{}|", app.autoeq_search)
    } else {
        app.autoeq_search.clone()
    };

    let mut list_col = div()
        .id("autoeq-list")
        .h(px(270.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(4.0));

    for (idx, prof) in results.into_iter().enumerate() {
        let is_sel = active_id.as_deref() == Some(prof.id.as_str());
        let pid = prof.id.clone();
        let name = prof.display_name();
        let meta = format!(
            "{} · {} · {} filters · {:.1} dB preamp",
            prof.kind,
            prof.source,
            prof.bands.len(),
            prof.preamp_db
        );
        list_col = list_col.child(
            div()
                .id(("autoeq-item", idx))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(if is_sel { p.accent_dim } else { p.surface2 })
                .border_1()
                .border_color(if is_sel { p.accent } else { p.border })
                .hover(move |s| s.bg(if is_sel { p.accent_dim } else { p.surface3 }))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_autoeq_profile(Some(pid.clone()), cx);
                }))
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
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_sel { p.accent } else { p.text })
                                .child(name),
                        )
                        .child(div().text_size(px(11.0)).text_color(p.muted).child(meta)),
                )
                .when(is_sel, |d| {
                    d.child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.accent)
                            .child("ACTIVE"),
                    )
                }),
        );
    }

    div()
        .id("autoeq-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x000000aa))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.show_autoeq_modal = false;
                if this.input_target == TextInputTarget::AutoEqSearch {
                    this.input_target = TextInputTarget::None;
                }
                cx.notify();
            }),
        )
        .child(
            div()
                .id("autoeq-modal-card")
                .w(px(560.0))
                .p(px(24.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border2)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                                .text_color(p.text)
                                .child("AutoEQ Headphone Correction"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.0))
                                .when(active_prof.is_some(), |d| {
                                    d.child(
                                        pill_button("Disable AutoEQ", false, p)
                                            .id("autoeq-clear")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_autoeq_profile(None, cx);
                                            })),
                                    )
                                })
                                .child(
                                    div()
                                        .id("close-autoeq-modal")
                                        .w(px(26.0))
                                        .h(px(26.0))
                                        .rounded_full()
                                        .bg(p.surface2)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.0))
                                        .text_color(p.muted)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.show_autoeq_modal = false;
                                            cx.notify();
                                        }))
                                        .child("✕"),
                                ),
                        ),
                )
                .child(eq_response_curve(&curve, 76.0, p.accent, p))
                .child(
                    div()
                        .id("autoeq-search-input")
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(12.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if search_focused { p.accent } else { p.border })
                        .text_size(px(13.0))
                        .text_color(if app.autoeq_search.is_empty() {
                            p.muted
                        } else {
                            p.text
                        })
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.input_target = TextInputTarget::AutoEqSearch;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
                        .child(search_label),
                )
                .child(list_col),
        )
        .into_any_element()
}

pub fn render_downloads_popover(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let mut rows = div().flex().flex_col().gap(px(8.0));
    if app.downloads.is_empty() {
        rows = rows.child(
            div()
                .py(px(12.0))
                .text_size(px(12.0))
                .text_color(p.muted)
                .child("No downloads yet. Paste a link in search or browse Online."),
        );
    } else {
        for (idx, job) in app.downloads.iter().take(6).enumerate() {
            let (status_txt, status_col) = match &job.status {
                DownloadStatus::Downloading => ("Downloading…", p.accent),
                DownloadStatus::Completed(_) => ("Done", p.green),
                DownloadStatus::Failed(_) => ("Failed", p.red),
            };
            rows = rows.child(
                div()
                    .id(("dl-pop-item", idx))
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
                            .child(job.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(status_col)
                            .child(status_txt),
                    ),
            );
        }
    }

    div()
        .id("downloads-popover-panel")
        .absolute()
        .top(px(52.0))
        .left(px(14.0))
        .w(px(330.0))
        .p(px(16.0))
        .rounded(px(16.0))
        .bg(p.surface)
        .border_1()
        .border_color(p.border2)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                        .child("Downloads"),
                )
                .child(
                    pill_button("Manage All →", false, p)
                        .id("dl-pop-manage")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_downloads_popover = false;
                            this.navigate(NavPage::Online, cx);
                        })),
                ),
        )
        .child(rows)
        .into_any_element()
}

pub fn render_followed_artists_modal(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    use lokal_core::releases::discovery_artist_key;
    use std::collections::{BTreeMap, HashSet};

    let followed_keys: HashSet<String> = app
        .settings
        .followed_artists
        .iter()
        .map(|n| discovery_artist_key(n))
        .collect();

    let mut by_key: BTreeMap<String, (String, bool)> = BTreeMap::new();
    for a in &app.library.artists {
        let k = discovery_artist_key(&a.name);
        if !k.is_empty() {
            by_key.entry(k).or_insert_with(|| (a.name.clone(), true));
        }
    }
    for name in &app.settings.followed_artists {
        let k = discovery_artist_key(name);
        if !k.is_empty() {
            by_key.entry(k).or_insert_with(|| (name.clone(), false));
        }
    }

    let mut all_artists: Vec<(String, String, bool)> = by_key
        .into_iter()
        .map(|(k, (n, in_lib))| (k, n, in_lib))
        .collect();
    all_artists.sort_by(|a, b| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase()));

    let needle = app.followed_artists_search.trim().to_ascii_lowercase();
    let shown: Vec<(String, String, bool)> = all_artists
        .iter()
        .filter(|(_, name, _)| needle.is_empty() || name.to_ascii_lowercase().contains(&needle))
        .cloned()
        .collect();

    let total_artists = all_artists.len();
    let followed_count = all_artists
        .iter()
        .filter(|(k, _, _)| followed_keys.contains(k))
        .count();
    let all_shown_followed = !shown.is_empty()
        && shown.iter().all(|(k, _, _)| followed_keys.contains(k));
    let shown_names: Vec<String> = shown.iter().map(|(_, n, _)| n.clone()).collect();

    let search_active = app.input_target == TextInputTarget::FollowedArtistsSearch;
    let search_disp = if app.followed_artists_search.is_empty() {
        if search_active { "Search artists…|".into() } else { "Search artists…".into() }
    } else if search_active {
        format!("{}|", app.followed_artists_search)
    } else {
        app.followed_artists_search.clone()
    };

    let mut list_el = div()
        .id("followed-artists-scroll")
        .max_h(px(300.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.0));

    if shown.is_empty() {
        list_el = list_el.child(
            div()
                .py(px(24.0))
                .flex()
                .justify_center()
                .text_size(px(12.0))
                .text_color(p.muted)
                .child(if total_artists == 0 {
                    "No artists yet. Add music or import from Spotify / Apple Music."
                } else {
                    "No artist matches your search."
                }),
        );
    } else {
        for (idx, (key, name, in_lib)) in shown.into_iter().enumerate() {
            let is_followed = followed_keys.contains(&key);
            let name_toggle = name.clone();
            list_el = list_el.child(
                div()
                    .id(("fa-row", idx))
                    .px(px(8.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .hover(move |s| s.bg(p.surface2))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_artists_followed(vec![name_toggle.clone()], !is_followed, cx);
                    }))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(16.0))
                            .h(px(16.0))
                            .flex_shrink_0()
                            .rounded(px(4.0))
                            .bg(if is_followed { p.accent } else { p.surface2 })
                            .border_1()
                            .border_color(if is_followed { p.accent } else { p.border2 })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(is_followed, |d| {
                                d.child(crate::icons::icon(crate::icons::CHECK, 11.0, p.accent_fg))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.0))
                            .text_color(p.text)
                            .truncate()
                            .child(name),
                    )
                    .when(!in_lib, |d| {
                        d.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.muted)
                                .child("Not in library"),
                        )
                    }),
            );
        }
    }

    let import_row = |service_id: &'static str, label: &'static str, desc: &'static str, placeholder: &'static str| {
        let asking = app.followed_import_service.as_deref() == Some(service_id);
        let busy = app.followed_import_busy && asking;
        let tok_active = asking && app.input_target == TextInputTarget::FollowedImportToken;
        let tok_disp = if app.followed_import_token.is_empty() {
            if tok_active { format!("{placeholder}|") } else { placeholder.to_string() }
        } else {
            let stars = "•".repeat(app.followed_import_token.chars().count().min(28));
            if tok_active { format!("{stars}|") } else { stars }
        };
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
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.0))
                            .text_color(p.muted)
                            .child(format!("{label} · {desc}")),
                    )
                    .child(
                        pill_button(
                            if busy {
                                "Importing…"
                            } else if asking {
                                "Save & import"
                            } else {
                                "Import"
                            },
                            false,
                            p,
                        )
                        .id(("fa-imp-btn", if service_id == "spotify" { 0usize } else { 1usize }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.start_import_followed_artists(service_id, cx);
                        })),
                    ),
            )
            .when(asking, |d| {
                d.child(
                    div()
                        .id(("fa-imp-tok", if service_id == "spotify" { 0usize } else { 1usize }))
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(if tok_active { p.accent } else { p.border })
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.followed_import_service = Some(service_id.to_string());
                                this.input_target = TextInputTarget::FollowedImportToken;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
                        .text_size(px(12.0))
                        .text_color(if app.followed_import_token.is_empty() { p.muted } else { p.text })
                        .truncate()
                        .child(tok_disp),
                )
            })
            .into_any_element()
    };

    div()
        .id("followed-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x000000aa))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.show_followed_artists_modal = false;
                this.input_target = TextInputTarget::None;
                cx.notify();
            }),
        )
        .child(
            div()
                .id("followed-modal-card")
                .w(px(520.0))
                .p(px(24.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border2)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                                .text_color(p.text)
                                .child("Followed artists"),
                        )
                        .child(
                            div()
                                .id("close-followed-modal")
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(999.0))
                                .bg(p.surface2)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_followed_artists_modal = false;
                                    this.input_target = TextInputTarget::None;
                                    cx.notify();
                                }))
                                .child(crate::icons::icon(crate::icons::CLOSE, 13.0, p.muted)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .child("Releases shows the newest albums and singles of the artists you follow."),
                )
                .child(
                    div()
                        .id("fa-search-box")
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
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
                                this.input_target = TextInputTarget::FollowedArtistsSearch;
                                this.text_selected_all = false;
                                cx.notify();
                            }),
                        )
                        .child(crate::icons::icon(crate::icons::SEARCH, 13.0, p.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.0))
                                .text_color(if app.followed_artists_search.is_empty() { p.muted } else { p.text })
                                .truncate()
                                .child(search_disp),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.muted)
                                .child(format!("{followed_count} artists followed of {total_artists}")),
                        )
                        .when(!shown_names.is_empty(), |d| {
                            let label = if all_shown_followed {
                                if needle.is_empty() { "Unfollow all" } else { "Unfollow these" }
                            } else if needle.is_empty() {
                                "Follow all"
                            } else {
                                "Follow these"
                            };
                            d.child(
                                div()
                                    .id("fa-toggle-all")
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_artists_followed(shown_names.clone(), !all_shown_followed, cx);
                                    }))
                                    .child(label),
                            )
                        }),
                )
                .child(list_el)
                .child(
                    div()
                        .pt(px(12.0))
                        .border_t_1()
                        .border_color(p.border)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.muted)
                                .child("IMPORT FROM"),
                        )
                        .child(import_row("spotify", "Spotify", "follow the artists you follow there", "sp_dc cookie value"))
                        .child(import_row("appleMusic", "Apple Music", "artists in your Apple Music library", "media-user-token value"))
                        .when_some(app.followed_import_error.clone(), |d, err| {
                            d.child(div().text_size(px(11.0)).text_color(p.red).child(err))
                        }),
                ),
        )
        .into_any_element()
}

pub fn render_online_album_modal(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let body: AnyElement = if app.catalogue_loading && app.online_album_page.is_none() {
        div()
            .py(px(32.0))
            .flex()
            .justify_center()
            .text_size(px(13.0))
            .text_color(p.muted)
            .child("Loading online album tracklist…")
            .into_any_element()
    } else if let Some(ref alb) = app.online_album_page {
        let mut tracks_el = div()
            .id("online-alb-tracks")
            .max_h(px(340.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.0));
        for (i, t) in alb.tracks.iter().enumerate() {
            let q = format!("{} {}", t.artist, t.title);
            let dur = lokal_core::model::format_duration(t.duration_ms.max(0) as f64 / 1000.0);
            tracks_el = tracks_el.child(
                div()
                    .id(("onl-alb-tr", i))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .hover(move |s| s.bg(p.surface2))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.show_online_album_modal = false;
                        this.online_query = q.clone();
                        this.navigate(NavPage::Online, cx);
                        this.run_online_search(cx);
                    }))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(24.0))
                            .text_right()
                            .text_size(px(12.0))
                            .text_color(p.muted)
                            .child(format!("{}", t.track_number.unwrap_or((i + 1) as i32))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.0))
                            .text_color(p.text)
                            .truncate()
                            .child(t.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(p.muted)
                            .child(dur),
                    ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(16.0))
                    .child(crate::widgets::artwork_box(
                        (!alb.artwork_url.is_empty()).then_some(alb.artwork_url.as_str()),
                        80.0,
                        12.0,
                        crate::widgets::accent_color_for_index(0),
                        p,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.text)
                                    .truncate()
                                    .child(alb.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(format!(
                                        "{}{}",
                                        alb.artist,
                                        alb.release_date
                                            .as_deref()
                                            .map(|d| format!(
                                                " · {}",
                                                lokal_core::releases::format_release_date_utc(d, alb.year)
                                            ))
                                            .unwrap_or_default()
                                    )),
                            )
                            .when_some(alb.genre.clone(), |d, g| {
                                d.child(div().text_size(px(11.0)).text_color(p.accent).child(g))
                            }),
                    ),
            )
            .child(tracks_el)
            .into_any_element()
    } else {
        div()
            .py(px(24.0))
            .flex()
            .justify_center()
            .text_size(px(13.0))
            .text_color(p.muted)
            .child("Album details unavailable online.")
            .into_any_element()
    };

    div()
        .id("online-alb-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x000000aa))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.show_online_album_modal = false;
                cx.notify();
            }),
        )
        .child(
            div()
                .id("online-alb-modal-card")
                .w(px(540.0))
                .p(px(24.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border2)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                                .text_color(p.muted)
                                .child("RELEASE DETAILS"),
                        )
                        .child(
                            div()
                                .id("close-online-alb-modal")
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(999.0))
                                .bg(p.surface2)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_online_album_modal = false;
                                    cx.notify();
                                }))
                                .child(crate::icons::icon(crate::icons::CLOSE, 13.0, p.muted)),
                        ),
                )
                .child(body),
        )
        .into_any_element()
}

pub fn render_playlist_settings_modal(
    app: &LokalApp,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let Some(pl_id) = app.playlist_edit_id.clone() else {
        return div().into_any_element();
    };
    let pl_opt = app.playlists.iter().find(|pl| pl.id == pl_id);
    let cover_path = pl_opt.and_then(|pl| pl.cover_path.clone());
    let has_custom_cover = cover_path.is_some();
    let mut mosaic = Vec::with_capacity(4);
    if let Some(pl) = pl_opt {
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

    let name_active = app.input_target == TextInputTarget::PlaylistNameEdit;
    let desc_active = app.input_target == TextInputTarget::PlaylistDescEdit;
    let name_disp = if name_active {
        format!("{}|", app.playlist_edit_name)
    } else if app.playlist_edit_name.is_empty() {
        "Playlist name".into()
    } else {
        app.playlist_edit_name.clone()
    };
    let desc_disp = if desc_active {
        format!("{}|", app.playlist_edit_desc)
    } else if app.playlist_edit_desc.is_empty() {
        "Add an optional description…".into()
    } else {
        app.playlist_edit_desc.clone()
    };

    let pl_id_pick = pl_id.clone();
    let pl_id_reset = pl_id.clone();
    let pl_id_del = pl_id.clone();

    div()
        .id("playlist-settings-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x000000aa))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.show_playlist_settings_modal = false;
                this.input_target = TextInputTarget::None;
                cx.notify();
            }),
        )
        .child(
            div()
                .id("playlist-settings-dialog")
                .w(px(500.0))
                .p(px(24.0))
                .rounded(px(16.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(16.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(18.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("Playlist Settings"),
                        )
                        .child(
                            div()
                                .id("close-pl-settings")
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(999.0))
                                .bg(p.surface2)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_playlist_settings_modal = false;
                                    this.input_target = TextInputTarget::None;
                                    cx.notify();
                                }))
                                .child(crate::icons::icon(crate::icons::CLOSE, 13.0, p.muted)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(16.0))
                        .child(crate::widgets::playlist_cover_box(
                            cover_path.as_deref(),
                            &mosaic,
                            96.0,
                            12.0,
                            false,
                            crate::widgets::accent_color_for_index(1),
                            p,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("pl-pick-cover-btn")
                                        .px(px(12.0))
                                        .py(px(8.0))
                                        .rounded(px(8.0))
                                        .bg(p.surface2)
                                        .border_1()
                                        .border_color(p.border)
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(p.text)
                                        .hover(|s| s.border_color(p.accent))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.pick_playlist_cover(pl_id_pick.clone(), cx);
                                        }))
                                        .child(if has_custom_cover {
                                            "Change cover image…"
                                        } else {
                                            "Upload cover image…"
                                        }),
                                )
                                .when(has_custom_cover, |d| {
                                    d.child(
                                        div()
                                            .id("pl-reset-cover-btn")
                                            .px(px(12.0))
                                            .py(px(8.0))
                                            .rounded(px(8.0))
                                            .bg(p.surface2)
                                            .border_1()
                                            .border_color(p.border)
                                            .cursor_pointer()
                                            .text_size(px(12.0))
                                            .text_color(p.muted)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.reset_playlist_cover(&pl_id_reset, cx);
                                            }))
                                            .child("Reset to automatic 2×2 cover"),
                                    )
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.muted2)
                                .child("NAME"),
                        )
                        .child(
                            div()
                                .id("pl-edit-name-input")
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(if name_active { p.accent } else { p.border })
                                .cursor_text()
                                .text_size(px(13.0))
                                .text_color(p.text)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.input_target = TextInputTarget::PlaylistNameEdit;
                                    this.text_selected_all = false;
                                    cx.notify();
                                }))
                                .child(name_disp),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.muted2)
                                .child("DESCRIPTION"),
                        )
                        .child(
                            div()
                                .id("pl-edit-desc-input")
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(if desc_active { p.accent } else { p.border })
                                .cursor_text()
                                .text_size(px(13.0))
                                .text_color(if app.playlist_edit_desc.is_empty() {
                                    p.muted2
                                } else {
                                    p.text
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.input_target = TextInputTarget::PlaylistDescEdit;
                                    this.text_selected_all = false;
                                    cx.notify();
                                }))
                                .child(desc_disp),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .pt(px(8.0))
                        .child(
                            div()
                                .id("pl-settings-delete-btn")
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .border_1()
                                .border_color(rgba(0xef444466))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgba(0xf87171ff))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.show_playlist_settings_modal = false;
                                    let _ = this.db.delete_playlist(&pl_id_del);
                                    this.playlists.retain(|pl| pl.id != pl_id_del);
                                    this.navigate(crate::app::NavPage::Library, cx);
                                }))
                                .child("Delete Playlist"),
                        )
                        .child(
                            div()
                                .id("pl-settings-save-btn")
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(999.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.save_playlist_settings(cx);
                                }))
                                .child("Save Changes"),
                        ),
                ),
        )
        .into_any_element()
}
