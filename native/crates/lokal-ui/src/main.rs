#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod artwork_cache;
mod backdrop;
mod butterchurn_host;
mod cover_flow_view;
mod design_tokens;
mod extra_pages;
mod flow_page;
mod fullscreen_views;
mod icons;
mod lyrics_view;
mod milkdrop;
mod modals;
mod pages;
mod settings_page;
mod smooth_scroll;
mod theme;
mod video_player;
mod views;
mod wave3_pages;
mod widgets;

use crate::app::{LokalApp, StartupPayload};
use gpui::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use std::borrow::Cow;
use std::time::Instant;

const CAL_SANS_VF_TTF: &[u8] = include_bytes!("../assets/CalSansVF.ttf");
const DISPLAY_FONT_TTF: &[u8] = include_bytes!("../../../../public/HammersmithOne-Regular.ttf");

fn main() {
    let process_start = Instant::now();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    // Load SQLite library BEFORE window/GPU init (avoids GPUI's startup waterfall stall!).
    let startup = StartupPayload::load_early(process_start);
    tracing::info!(
        "lokal-core ready in {:.1} ms ({} tracks, {:.1} MiB RSS)",
        startup.telemetry.db_load_ms,
        startup.tracks.len(),
        startup.telemetry.rss_mib
    );

    let mut startup_opt = Some(startup);

    gpui_platform::application().run(move |cx| {
        let _ = cx.text_system().add_fonts(vec![
            Cow::Borrowed(CAL_SANS_VF_TTF),
            Cow::Borrowed(DISPLAY_FONT_TTF),
        ]);

        let bounds = Bounds::centered(None, size(px(1420.0), px(880.0)), cx);
        let payload = startup_opt.take().expect("startup payload already consumed");

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Lokal Music".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                focus: true,
                show: true,
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| LokalApp::new(payload, window, cx)),
        )
        .detach();

        cx.activate(true);
    });
}
