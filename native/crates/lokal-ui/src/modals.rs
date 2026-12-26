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
            .py(px(7.0))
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
                .p(px(22.0))
                .rounded(px(18.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border2)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(16.0))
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
                        .rounded(px(10.0))
                        .bg(if is_direct { p.accent_dim } else { p.surface2 })
                        .border_1()
                        .border_color(if is_direct { p.accent } else { p.border })
                        .text_size(px(11.5))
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
                .rounded(px(9.0))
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
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_sel { p.accent } else { p.text })
                                .child(name),
                        )
                        .child(div().text_size(px(10.5)).text_color(p.muted).child(meta)),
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
                .p(px(22.0))
                .rounded(px(18.0))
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
                                .text_size(px(16.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("AutoEQ Headphone Correction"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(6.0))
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
                        .rounded(px(10.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if search_focused { p.accent } else { p.border })
                        .text_size(px(12.5))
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
    let mut rows = div().flex().flex_col().gap(px(6.0));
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
                    .px(px(10.0))
                    .py(px(7.0))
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
                            .text_size(px(10.5))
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
        .p(px(14.0))
        .rounded(px(14.0))
        .bg(p.surface)
        .border_1()
        .border_color(p.border2)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .flex()
        .flex_col()
        .gap(px(10.0))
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
