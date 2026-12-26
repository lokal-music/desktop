use crate::app::{ExtendedOnlineTab, LokalApp, TextInputTarget, VisualizerStyle};
use crate::theme::{ThemePalette, rgb_with_alpha};
use crate::widgets::{artwork_box, pill_button};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, rgb, rgba,
};
use lokal_core::dsp::SPECTRUM_BANDS;
use lokal_core::model::{RgbColor, format_duration};
use lokal_core::online::{DownloadFormat, DownloadStatus, OnlineSource};

pub fn render_online(app: &mut LokalApp, _window: &mut Window, cx: &mut Context<LokalApp>) -> AnyElement {
    let p = app.palette();
    let search_focused = app.input_target == TextInputTarget::OnlineSearch;
    let link_focused = app.input_target == TextInputTarget::PasteLink;

    let search_display = if app.online_query.is_empty() {
        if search_focused {
            "Search YouTube, SoundCloud, or Addons + Enter…|".into()
        } else {
            "Search songs online across YouTube, SoundCloud & Addons…".into()
        }
    } else if search_focused {
        format!("{}|", app.online_query)
    } else {
        app.online_query.clone()
    };

    let link_display = if app.paste_link_url.is_empty() {
        if link_focused {
            "Paste YouTube / SoundCloud / Bandcamp link (Ctrl+V) + Enter|".into()
        } else {
            "Paste a song, album, or playlist URL to download straight into your library…".into()
        }
    } else if link_focused {
        format!("{}|", app.paste_link_url)
    } else {
        app.paste_link_url.clone()
    };

    let mut source_pills = div().flex().flex_row().gap(px(6.0)).flex_wrap();
    for (lbl, tab) in [
        ("YouTube / SoundCloud / Addons", ExtendedOnlineTab::Standard),
        ("Soulseek (slskd)", ExtendedOnlineTab::Soulseek),
        ("Kouzu (Lossless FLAC)", ExtendedOnlineTab::Kouzu),
        ("Monochrome", ExtendedOnlineTab::Monochrome),
    ] {
        source_pills = source_pills.child(
            pill_button(lbl, app.ext_online_tab == tab, p)
                .id(("ext-onl-tab", tab as usize))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ext_online_tab = tab;
                    cx.notify();
                })),
        );
    }
    if app.ext_online_tab == ExtendedOnlineTab::Standard {
        for src in OnlineSource::ALL {
            let active = app.online_source == src;
            source_pills = source_pills.child(
                pill_button(src.label(), active, p)
                    .id(("onl-src", src as usize))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.online_source = src;
                        cx.notify();
                    })),
            );
        }
    }

    let mut fmt_pills = div().flex().flex_row().gap(px(5.0)).flex_wrap();
    for fmt in DownloadFormat::ALL {
        let active = app.settings.download_format == fmt;
        fmt_pills = fmt_pills.child(
            pill_button(fmt.label(), active, p)
                .id(("dl-fmt", fmt as usize))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.download_format = fmt;
                    this.save_settings();
                    cx.notify();
                })),
        );
    }

    // Online search results list (switches cleanly across Standard / Soulseek / Kouzu / Monochrome)
    let mut results_col = div().flex().flex_col().gap(px(8.0));
    if app.ext_online_tab == ExtendedOnlineTab::Soulseek {
        results_col = results_col.child(
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .child(
                    pill_button(
                        if app.ext_online_loading { "Searching slskd…" } else { "Search Soulseek (slskd)" },
                        true,
                        p,
                    )
                    .id("slskd-run-search")
                    .on_click(cx.listener(|this, _, _, cx| this.run_soulseek_search(cx))),
                )
                .child(
                    pill_button("Test Connection", false, p)
                        .id("slskd-test-btn")
                        .on_click(cx.listener(|this, _, _, cx| this.test_soulseek_connection(cx))),
                ),
        );
        for (idx, sf) in app.soulseek_results.iter().enumerate() {
            let sf_clone = sf.clone();
            results_col = results_col.child(
                div()
                    .id(("slskd-res", idx))
                    .px(px(14.0))
                    .py(px(9.0))
                    .rounded(px(11.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).truncate().child(sf.display_name.clone()))
                            .child(div().text_size(px(11.0)).text_color(p.muted).child(format!("{} · {} · {:.1} MB", sf.username, sf.quality_label, sf.size_bytes as f64 / (1024.0 * 1024.0)))),
                    )
                    .child(
                        div()
                            .id(("slskd-dl", idx))
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .bg(p.accent)
                            .text_size(px(11.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.accent_fg)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| this.enqueue_soulseek_file(sf_clone.clone(), cx)))
                            .child("↓ Download"),
                    ),
            );
        }
    } else if app.ext_online_tab == ExtendedOnlineTab::Monochrome {
        results_col = results_col.child(
            pill_button(
                if app.ext_online_loading { "Searching Monochrome…" } else { "Search Monochrome" },
                true,
                p,
            )
            .id("mono-run-search")
            .on_click(cx.listener(|this, _, _, cx| this.run_monochrome_search(cx))),
        );
        for (_idx, mt) in app.monochrome_results.iter().enumerate() {
            results_col = results_col.child(
                div()
                    .px(px(14.0))
                    .py(px(9.0))
                    .rounded(px(11.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("{} — {}", mt.title, mt.artist)))
                    .child(div().text_size(px(11.0)).text_color(p.muted).child(mt.quality.clone())),
            );
        }
    } else if app.ext_online_tab == ExtendedOnlineTab::Kouzu {
        results_col = results_col.child(
            div()
                .p(px(14.0))
                .rounded(px(12.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .text_size(px(12.5))
                .text_color(p.muted)
                .child(if app.settings.kouzu_api_key.trim().is_empty() {
                    "Configure your Kouzu API Key in Settings → Integrations to resolve lossless FLAC streams by YouTube video ID."
                } else {
                    "Kouzu API Key configured — ready to resolve lossless FLAC streams for 11-character YouTube video IDs."
                }),
        );
    } else {
    for (idx, tr) in app.online_results.iter().enumerate() {
        let tr_stream = tr.clone();
        let tr_dl = tr.clone();
        results_col = results_col.child(
            div()
                .id(("onl-res", idx))
                .px(px(14.0))
                .py(px(10.0))
                .rounded(px(12.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .hover(move |s| s.bg(p.surface2))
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
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .truncate()
                                .child(tr.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(p.muted)
                                .truncate()
                                .child(format!(
                                    "{} · {}{}",
                                    tr.artist,
                                    tr.source_label,
                                    if tr.duration_secs > 1.0 {
                                        format!(" · {}", format_duration(tr.duration_secs))
                                    } else {
                                        String::new()
                                    }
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
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(999.0))
                                .bg(p.surface2)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.blue)
                                .child(tr.quality_hint.clone().unwrap_or_else(|| tr.source_label.clone())),
                        )
                        .child(
                            div()
                                .id(("onl-stream", idx))
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(p.accent)
                                .text_size(px(11.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.stream_online_track(tr_stream.clone(), cx);
                                }))
                                .child("▶ Stream"),
                        )
                        .child(
                            div()
                                .id(("onl-dl", idx))
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(p.border)
                                .text_size(px(11.5))
                                .text_color(p.text)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.surface3))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.download_online_result(tr_dl.clone(), cx);
                                }))
                                .child("↓ Save"),
                        ),
                ),
        );
    }
    }

    // Download Queue list (with Retry & Remove per job)
    let mut dl_col = div().flex().flex_col().gap(px(6.0));
    for (idx, job) in app.downloads.iter().enumerate() {
        let is_failed = matches!(job.status, DownloadStatus::Failed(_));
        let (badge_txt, badge_col) = match &job.status {
            DownloadStatus::Downloading => ("DOWNLOADING…".into(), p.accent),
            DownloadStatus::Completed(_) => ("SAVED TO LIBRARY".into(), p.green),
            DownloadStatus::Failed(e) => (format!("FAILED: {e}"), p.red),
        };
        let jid_retry = job.id.clone();
        let jid_rm = job.id.clone();
        dl_col = dl_col.child(
            div()
                .id(("dl-job", idx))
                .px(px(12.0))
                .py(px(8.0))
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
                                .child(job.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(p.muted)
                                .child(job.source_label.clone()),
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
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(badge_col)
                                .child(badge_txt),
                        )
                        .when(is_failed, |d| {
                            d.child(
                                div()
                                    .id(("dl-retry", idx))
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .bg(p.accent)
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.accent_fg)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.retry_download(&jid_retry, cx);
                                    }))
                                    .child("↻ Retry"),
                            )
                        })
                        .child(
                            div()
                                .id(("dl-rm", idx))
                                .px(px(6.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(p.surface3)
                                .text_size(px(10.5))
                                .text_color(p.muted)
                                .hover(move |s| s.text_color(p.red))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_download(&jid_rm, cx);
                                }))
                                .child("✕"),
                        ),
                ),
        );
    }

    div()
        .id("online-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(28.0))
        .py(px(24.0))
        .pb(px(116.0))
        .flex()
        .flex_col()
        .gap(px(20.0))
        // Header + Status pills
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
                                .child("Online Search & Downloader"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(p.muted)
                                .child("Stream or save from YouTube, SoundCloud, Bandcamp, and installed Eclipse/Lokal addons"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(999.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(if app.ytdlp_installed { p.green } else { p.border })
                                .text_size(px(11.0))
                                .text_color(if app.ytdlp_installed { p.green } else { p.muted })
                                .child(if app.ytdlp_installed {
                                    "● yt-dlp Ready"
                                } else {
                                    "○ yt-dlp Not on PATH"
                                }),
                        )
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(999.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(p.border)
                                .text_size(px(11.0))
                                .text_color(p.text)
                                .child(format!("{} Addons", app.settings.installed_addons.len())),
                        ),
                ),
        )
        // Unified Online Search Card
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
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("online-search-input")
                                .flex_1()
                                .h(px(38.0))
                                .px(px(14.0))
                                .rounded(px(10.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(if search_focused { p.accent } else { p.border })
                                .flex()
                                .items_center()
                                .cursor_text()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.input_target = TextInputTarget::OnlineSearch;
                                        this.text_selected_all = false;
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(if app.online_query.is_empty() {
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
                                .id("online-search-go")
                                .px(px(18.0))
                                .h(px(38.0))
                                .rounded(px(10.0))
                                .bg(p.accent)
                                .text_size(px(12.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.run_online_search(cx)))
                                .child(if app.online_searching { "Searching…" } else { "Search" }),
                        ),
                )
                .child(source_pills),
        )
        // Paste-a-Link Downloader Card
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
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted)
                        .child("PASTE A LINK TO DOWNLOAD DIRECTLY INTO YOUR LIBRARY"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("paste-link-input")
                                .flex_1()
                                .h(px(36.0))
                                .px(px(12.0))
                                .rounded(px(9.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(if link_focused { p.accent } else { p.border })
                                .flex()
                                .items_center()
                                .cursor_text()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.input_target = TextInputTarget::PasteLink;
                                        this.text_selected_all = false;
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(if app.paste_link_url.is_empty() {
                                            p.muted
                                        } else {
                                            p.text
                                        })
                                        .truncate()
                                        .child(link_display),
                                ),
                        )
                        .child(
                            div()
                                .id("paste-link-dl-btn")
                                .px(px(16.0))
                                .h(px(36.0))
                                .rounded(px(9.0))
                                .bg(p.surface2)
                                .border_1()
                                .border_color(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent)
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.download_pasted_link(cx)))
                                .child("↓ Download URL"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(div().text_size(px(11.5)).text_color(p.muted).child("Format:"))
                        .child(fmt_pills),
                ),
        )
        // Results Section
        .when(!app.online_results.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.muted)
                            .child(format!("RESULTS ({})", app.online_results.len())),
                    )
                    .child(results_col),
            )
        })
        // Download Queue Section
        .when(!app.downloads.is_empty(), |d| {
            d.child(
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
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.muted)
                                    .child(format!("DOWNLOADS ({})", app.downloads.len())),
                            )
                            .child(
                                div()
                                    .id("clear-completed-dl")
                                    .text_size(px(11.0))
                                    .text_color(p.muted)
                                    .hover(move |s| s.text_color(p.accent))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.clear_completed_downloads(cx);
                                    }))
                                    .child("Clear Completed"),
                            ),
                    )
                    .child(dl_col),
            )
        })
        .into_any_element()
}

pub fn render_cast_remote(
    app: &mut LokalApp,
    _window: &mut Window,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let p = app.palette();
    let remote_on = app.remote_server.is_some();
    let remote_url = app
        .remote_server
        .as_ref()
        .map(|s| s.base_url())
        .unwrap_or_else(|| "Server stopped".into());
    let copy_url = remote_url.clone();
    let connected = app
        .remote_server
        .as_ref()
        .map(|s| s.connected_devices())
        .unwrap_or_default();

    let mut conn_col = div().flex().flex_col().gap(px(6.0));
    if connected.is_empty() {
        conn_col = conn_col.child(
            div()
                .text_size(px(12.0))
                .text_color(p.muted)
                .child("Open the URL above on your phone browser or Lokal Mobile (auto-discovered via UDP :47832)."),
        );
    } else {
        for dev in &connected {
            conn_col = conn_col.child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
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
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(format!("📱 {}", dev.name)),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.muted)
                                    .child(dev.platform.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.green)
                            .child("● Connected"),
                    ),
            );
        }
    }

    let mut cast_col = div().flex().flex_col().gap(px(8.0));
    if app.cast_devices.is_empty() {
        cast_col = cast_col.child(
            div()
                .text_size(px(12.5))
                .text_color(p.muted)
                .child(if app.cast_scanning {
                    "Sending SSDP multicast discovery on LAN…"
                } else {
                    "Click Scan LAN to find UPnP / DLNA speakers, WiiM, Sonos, Kodi, or Smart TVs on your Wi-Fi."
                }),
        );
    } else {
        for (idx, dev) in app.cast_devices.iter().enumerate() {
            let is_active = app
                .active_cast_device
                .as_ref()
                .map(|a| a.id == dev.id)
                .unwrap_or(false);
            let dev_cast = dev.clone();
            let dev_stop = dev.clone();
            cast_col = cast_col.child(
                div()
                    .id(("cast-dev", idx))
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(px(12.0))
                    .bg(if is_active { p.accent_dim } else { p.surface2 })
                    .border_1()
                    .border_color(if is_active { p.accent } else { p.border })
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
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if is_active { p.accent } else { p.text })
                                    .child(dev.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(p.muted)
                                    .child(dev.location.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id(("cast-go", idx))
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(p.accent)
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.accent_fg)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.cast_current_to_device(dev_cast.clone(), cx);
                                    }))
                                    .child("⎚ Cast Current Track"),
                            )
                            .when(is_active, |d| {
                                d.child(
                                    div()
                                        .id(("cast-stop", idx))
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .bg(p.surface)
                                        .border_1()
                                        .border_color(p.red)
                                        .text_size(px(11.5))
                                        .text_color(p.red)
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.stop_casting(dev_stop.clone(), cx);
                                        }))
                                        .child("■ Stop"),
                                )
                            }),
                    ),
            );
        }
    }

    div()
        .id("cast-remote-scroll")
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
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(26.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child("Lokal Link v2 · Remote & Handoff"),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(p.muted)
                        .child("Real-time 60fps SSE Phone Remote PWA, 1-tap Handoff, UDP LAN Discovery (:47832), and UPnP/DLNA Cast"),
                ),
        )
        // Lokal Link v2 Server Card
        .child(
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
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.text)
                                        .child(format!(
                                            "LOKAL LINK v2 SERVER · {}",
                                            app.settings.remote_device_name
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(p.muted)
                                        .child("Control playback, synced lyrics, queue, audio outputs, and hand off audio seamlessly to your phone."),
                                ),
                        )
                        .child(
                            div()
                                .id("toggle-remote-srv")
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
                                    "● Lokal Link: ON"
                                } else {
                                    "○ Start Lokal Link"
                                }),
                        ),
                )
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(10.0))
                        .rounded(px(10.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(if remote_on { p.accent } else { p.border })
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if remote_on { p.accent } else { p.muted })
                                .child(remote_url),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .when(remote_on, |d| {
                                    d.child(
                                        div()
                                            .id("cast-copy-url")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(7.0))
                                            .bg(p.surface3)
                                            .text_size(px(11.0))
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
                                })
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.muted)
                                        .child(if app.settings.remote_require_pin {
                                            format!("PIN: {}", app.settings.remote_pin)
                                        } else {
                                            "Open LAN".into()
                                        }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.muted2)
                                .child(format!("CONNECTED DEVICES ({})", connected.len())),
                        )
                        .child(conn_col),
                ),
        )
        // UPnP / DLNA Cast Card
        .child(
            div()
                .p(px(20.0))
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
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child("UPnP / DLNA SPEAKERS & TVs"),
                        )
                        .child(
                            div()
                                .id("scan-upnp-btn")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(9.0))
                                .bg(p.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.scan_cast_devices(cx)))
                                .child(if app.cast_scanning {
                                    "Scanning LAN…"
                                } else {
                                    "◈ Scan LAN Devices"
                                }),
                        ),
                )
                .child(cast_col),
        )
        .into_any_element()
}

/// 4-Mode GPU-accelerated Audio Visualizer driven by `lokal-core`'s 32-band FFT.
pub fn render_visualizer_stage(
    style: VisualizerStyle,
    bands: &[f32; SPECTRUM_BANDS],
    dominant: RgbColor,
    art: Option<&str>,
    title: String,
    artist: String,
    p: ThemePalette,
    cx: &mut Context<LokalApp>,
) -> AnyElement {
    let mut style_bar = div().flex().flex_row().gap(px(6.0));
    for s in VisualizerStyle::ALL {
        let active = style == s;
        style_bar = style_bar.child(
            pill_button(s.label(), active, p)
                .id(("viz-style", s as usize))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.visualizer_style = s;
                    cx.notify();
                })),
        );
    }

    let canvas_el: AnyElement = match style {
        VisualizerStyle::SpectrumBars => {
            let mut row = div()
                .h(px(330.0))
                .flex()
                .flex_row()
                .items_end()
                .gap(px(8.0));
            for &lvl in bands {
                let c = lvl.clamp(0.0, 1.0);
                let h = (c * 310.0).max(6.0);
                row = row.child(
                    div()
                        .w(px(20.0))
                        .h(px(h))
                        .rounded(px(5.0))
                        .bg(if c > 0.72 {
                            p.accent
                        } else {
                            rgb_with_alpha(dominant, 0.85).into()
                        })
                        .border_t_2()
                        .border_color(rgb(0xffffff)),
                );
            }
            row.into_any_element()
        }
        VisualizerStyle::MirroredWaves => {
            let mut row = div()
                .h(px(330.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(7.0));
            for &lvl in bands {
                let c = lvl.clamp(0.0, 1.0);
                let h = (c * 310.0).max(8.0);
                row = row.child(
                    div()
                        .w(px(18.0))
                        .h(px(h))
                        .rounded_full()
                        .bg(if c > 0.65 { p.accent } else { rgba(0xffffffcc) }),
                );
            }
            row.into_any_element()
        }
        VisualizerStyle::OrbitalPulse => {
            let bass: f32 = bands[0..6].iter().sum::<f32>() / 6.0;
            let mids: f32 = bands[6..18].iter().sum::<f32>() / 12.0;
            let highs: f32 = bands[18..32].iter().sum::<f32>() / 14.0;
            let r1 = 230.0 + bass * 130.0;
            let r2 = 200.0 + mids * 100.0;
            let r3 = 178.0 + highs * 70.0;
            div()
                .h(px(360.0))
                .w(px(360.0))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(r1))
                        .h(px(r1))
                        .rounded_full()
                        .border_2()
                        .border_color(rgb_with_alpha(dominant, 0.55))
                        .bg(rgb_with_alpha(dominant, 0.14))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .w(px(r2))
                                .h(px(r2))
                                .rounded_full()
                                .border_2()
                                .border_color(p.accent)
                                .bg(rgba(0x00000033))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .w(px(r3))
                                        .h(px(r3))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(rgba(0xffffff66))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(artwork_box(art, 152.0, 999.0, dominant, p)),
                                ),
                        ),
                )
                .into_any_element()
        }
        VisualizerStyle::Anomaly => {
            let bass: f32 = bands[0..6].iter().sum::<f32>() / 6.0;
            let mids: f32 = bands[6..18].iter().sum::<f32>() / 12.0;
            let highs: f32 = bands[18..32].iter().sum::<f32>() / 14.0;
            let mut field = div()
                .relative()
                .w(px(380.0))
                .h(px(320.0))
                .flex()
                .items_center()
                .justify_center();
            for ring in 0..5usize {
                let sz = 92.0 + ring as f32 * 56.0 + (if ring % 2 == 0 { bass } else { mids }) * 44.0;
                field = field.child(
                    div()
                        .absolute()
                        .w(px(sz))
                        .h(px(sz))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb_with_alpha(
                            dominant,
                            (0.24 + highs * 0.45 - ring as f32 * 0.04).clamp(0.08, 0.9),
                        ))
                        .bg(rgb_with_alpha(dominant, (0.14 - ring as f32 * 0.02).max(0.02))),
                );
            }
            field
                .child(
                    div()
                        .w(px(64.0 + bass * 42.0))
                        .h(px(64.0 + bass * 42.0))
                        .rounded_full()
                        .bg(crate::theme::flow_orb_gradient(p.accent)),
                )
                .into_any_element()
        }
        VisualizerStyle::Lightning => {
            let bass: f32 = bands[0..8].iter().sum::<f32>() / 8.0;
            let mut bolts = div()
                .h(px(300.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0));
            for (i, &lvl) in bands.iter().enumerate() {
                let h = (lvl.clamp(0.05, 1.0) * 280.0 + bass * 30.0).min(300.0);
                let shift = ((i as f32 * 1.9).sin() * 26.0 * (0.3 + lvl)).round();
                bolts = bolts.child(
                    div()
                        .w(px(6.0))
                        .h(px(h))
                        .mt(px(shift.max(0.0)))
                        .mb(px((-shift).max(0.0)))
                        .rounded_full()
                        .bg(if lvl > 0.62 {
                            gpui::rgb(0xffffff)
                        } else if i % 2 == 0 {
                            p.blue
                        } else {
                            p.purple
                        }),
                );
            }
            bolts.into_any_element()
        }
        VisualizerStyle::MilkDrop => {
            let mut kaleido = div()
                .h(px(320.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0));
            for i in 0..SPECTRUM_BANDS {
                let mirror = if i < SPECTRUM_BANDS / 2 {
                    SPECTRUM_BANDS / 2 - 1 - i
                } else {
                    i - SPECTRUM_BANDS / 2
                };
                let lvl = bands[mirror].clamp(0.04, 1.0);
                let hue_pick = match i % 4 {
                    0 => p.accent,
                    1 => p.purple,
                    2 => p.blue,
                    _ => p.green,
                };
                kaleido = kaleido.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .w(px(12.0))
                                .h(px((lvl * 145.0).max(8.0)))
                                .rounded_full()
                                .bg(hue_pick),
                        )
                        .child(
                            div()
                                .w(px(12.0))
                                .h(px((lvl * 145.0).max(8.0)))
                                .rounded_full()
                                .opacity(0.62)
                                .bg(hue_pick),
                        ),
                );
            }
            kaleido.into_any_element()
        }
        VisualizerStyle::PrismMatrix => {
            let rows_n = 10usize;
            let mut cols = div().flex().flex_row().gap(px(5.0)).h(px(280.0)).items_end();
            for &lvl in bands {
                let lit = ((lvl.clamp(0.0, 1.0) * rows_n as f32).round() as usize).min(rows_n);
                let mut col = div().flex().flex_col().gap(px(5.0));
                for r in (0..rows_n).rev() {
                    let is_on = r < lit;
                    let cell_col = if !is_on {
                        rgba(0xffffff12)
                    } else if r >= 8 {
                        p.red
                    } else if r >= 6 {
                        p.accent
                    } else {
                        p.green
                    };
                    col = col.child(
                        div()
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(4.0))
                            .bg(cell_col),
                    );
                }
                cols = cols.child(col);
            }
            cols.into_any_element()
        }
    };

    div()
        .flex_1()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(24.0))
        .child(style_bar)
        .child(canvas_el)
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(26.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(14.5))
                        .text_color(rgba(0xffffffb8))
                        .child(artist),
                ),
        )
        .into_any_element()
}
