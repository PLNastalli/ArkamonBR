#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
mod input;
mod logger;
mod net;
mod overlay;
mod rich;
mod settings;
mod tasks;
mod theme;
mod updater;
mod views;
mod winops;

use std::borrow::Cow;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use gpui::{
    App, AppContext, Bounds, KeyBinding, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};
use gpui_platform::application;
use helios_core::config::Config;
use helios_core::distro::DistributionApi;
use helios_core::paths;

use crate::app::LauncherApp;
use crate::assets::Assets;
use crate::input::{Backspace, Copy, Cut, Delete, End, Home, Left, Paste, Right, SelectAll, SelectLeft, SelectRight};

fn main() {
    // Detached Discord Rich Presence helper: keeps the activity alive while the
    // game runs even after the launcher window is closed. Must run before the
    // single-instance mutex and before any GPUI/window initialization.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--discord-presence") {
        if let Some(payload) = args.get(i + 1) {
            helios_core::discord::run_presence_daemon(payload);
        }
        return;
    }
    logger::init();
    log::info!(
        "Starting ArkamonBR Launcher {} (Rust / GPUI native)",
        helios_core::util::LAUNCHER_VERSION
    );
    // Single instance: a second launch focuses the existing window and exits.
    if !winops::acquire_single_instance() {
        log::info!("Another ArkamonBR instance is already running; focused the existing window.");
        return;
    }
    updater::cleanup_old_exe();

    application()
        .with_assets(Assets)
        .with_http_client(net::GpuiHttpClient::new())
        .run(|cx: &mut App| {
        let fonts: Vec<Cow<'static, [u8]>> = vec![
            Cow::Borrowed(include_bytes!("../../../assets/fonts/Avenir-Book.ttf").as_slice()),
            Cow::Borrowed(include_bytes!("../../../assets/fonts/Avenir-Medium.ttf").as_slice()),
            Cow::Borrowed(include_bytes!("../../../assets/fonts/Avenir-Heavy.ttf").as_slice()),
            Cow::Borrowed(include_bytes!("../../../assets/fonts/Avenir-Black.ttf").as_slice()),
            Cow::Borrowed(include_bytes!("../../../assets/fonts/Avenir-Roman.ttf").as_slice()),
            Cow::Borrowed(include_bytes!("../../../assets/fonts/Avenir-Light.ttf").as_slice()),
            Cow::Borrowed(include_bytes!("../../../assets/fonts/Ringbearer.ttf").as_slice()),
        ];
        if let Err(e) = cx.text_system().add_fonts(fonts.into()) {
            log::error!("Failed to load application fonts: {:#}", e);
        }
        for f in cx.text_system().all_font_names() {
            let l = f.to_lowercase();
            if l.contains("avenir") || l.contains("ringbearer") {
                log::info!("available font family: {}", f);
            }
        }

        cx.bind_keys([
            KeyBinding::new("backspace", Backspace, Some("TextInput")),
            KeyBinding::new("delete", Delete, Some("TextInput")),
            KeyBinding::new("left", Left, Some("TextInput")),
            KeyBinding::new("right", Right, Some("TextInput")),
            KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
            KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
            KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
            KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
            KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
            KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
            KeyBinding::new("home", Home, Some("TextInput")),
            KeyBinding::new("end", End, Some("TextInput")),
        ]);

        paths::migrate_legacy();
        let launcher_dir = paths::launcher_directory();
        let (config, first_launch) = match Config::load(&launcher_dir) {
            Ok(v) => v,
            Err(e) => {
                log::error!("Failed to load configuration: {:#}", e);
                (Config::default(), true)
            }
        };
        let data_dir = config.data_directory();
        // Distribution: the executable embeds a fallback copy of its distribution
        // (assets/distribution.json) and pulls the current one from the repo on
        // every start/launch, so mod/config updates apply without a new exe.
        const REMOTE_DISTRO_URL: &str =
            "https://raw.githubusercontent.com/PLNastalli/ArkamonBR/main/assets/distribution.json";
        let bundled_distro = include_str!("../../../assets/distribution.json");
        let _ = std::fs::create_dir_all(&launcher_dir);
        let local_distro = launcher_dir.join("distribution.json");
        if !local_distro.exists() {
            if let Err(e) = std::fs::write(&local_distro, bundled_distro) {
                log::warn!("Failed to write bundled distribution.json: {}", e);
            }
        }
        let distro_api = Arc::new(DistributionApi::new(
            &launcher_dir,
            &paths::common_dir(&data_dir),
            &paths::instance_dir(&data_dir),
            REMOTE_DISTRO_URL,
        ));
        let bounds = Bounds::centered(None, size(px(980.), px(552.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("ArkamonBR".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(980.), px(552.))),
                is_resizable: true,
                is_movable: true,
                is_minimizable: true,
                ..Default::default()
            },
            move |_window, cx| {
                cx.new(|cx| {
                    let mut app = LauncherApp::new(
                        launcher_dir.clone(),
                        config.clone(),
                        first_launch,
                        distro_api.clone(),
                        cx,
                    );
                    app.start_init(cx);
                    app
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}