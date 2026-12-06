//! Playhead 1.0: the native app. Start-up only; everything else lives in its own module.

#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
mod features;
mod logging;
mod platform;
mod stores;
mod telemetry;
mod theme;
mod widgets;
mod window;

use futures::StreamExt;
use gpui_kit::{App, AppContext};
use playhead_model::paths::DataPaths;

/// Playhead's identity on Windows (AppUserModelID), as Electron 0.4 set it and as the installer
/// writes it on the Start menu and desktop shortcuts (`scripts/packaging/playhead.nsi`).
const APP_USER_MODEL_ID: &str = "com.playhead.app";

fn main() {
    logging::init();
    log::info!(
        "Playhead {} starting on {} {}",
        stores::updater::CURRENT_VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let paths = DataPaths::resolve();
    let Some(mut instance_guard) = platform::single_instance::acquire(&paths.root) else {
        // Said at warning level so it shows without RUST_LOG: a launch that only wakes a stuck
        // window otherwise exits with no output at all.
        log::warn!("Playhead is already running; brought that window forward instead");
        return;
    };
    #[cfg(target_os = "linux")]
    platform::desktop_entry::register();
    let application = gpui_kit::application().with_assets(assets::Assets);
    // Clicking the Dock icon brings the hidden window back, like Electron's `activate`.
    application.on_reopen(|cx| {
        cx.activate(true);
        if let Some(window) = cx.windows().first() {
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
    });
    // Route `playhead://` deep links (e.g. SoundCloud OAuth callbacks) into IntegrationsStore.
    application.on_open_urls(platform::deep_link::push_urls);
    application.run(move |cx: &mut App| {
        // Before any window: on Windows this is the process's AppUserModelID, the one Electron
        // 0.4 used, so taskbar pins and Start menu shortcuts group with the window and the
        // system media controls name the app. Elsewhere it only names the app.
        cx.set_app_identity(APP_USER_MODEL_ID, "Playhead");
        gpui_kit::init(cx);
        if let Err(error) = theme::register(cx) {
            eprintln!("could not load bundled fonts: {error}");
        }
        if let Err(error) = theme::install_component_theme(cx) {
            eprintln!("could not load the Playhead theme: {error}");
        }
        app::bind_keys(cx);
        widgets::menu::install(cx);
        widgets::menu::bind_keys(cx);
        platform::menu::install(cx);
        platform::about::set_dock_icon();
        let options = window::window_options(&paths, cx);
        let paths = paths.clone();
        let paths_on_close = paths.clone();
        let main = cx
            .open_window(options, |window, cx| {
                cx.new(|cx| app::PlayheadApp::new(paths, window, cx))
            })
            .expect("the main window should open");
        let _ = main.update(cx, |_, window, cx| {
            window.on_window_should_close(cx, move |window, cx| {
                let state = window::frame_of(window.window_bounds());
                let _ = state.write(&paths_on_close.window_state());
                platform::menu::close_window(Some(window), cx);
                // The window stays, hidden, for the Dock or the tray to show again.
                !platform::menu::close_keeps_running()
            });
        });
        #[cfg(target_os = "windows")]
        platform::tray::install(cx);
        // Keep the single-instance lock alive for the app lifetime and reveal the main window
        // whenever a second instance forwards a launch or `playhead://` deep link.
        cx.spawn(async move |cx| {
            while instance_guard.reveal_rx.next().await.is_some() {
                cx.update(|cx| {
                    cx.activate(true);
                    if let Some(window) = cx.windows().first() {
                        let _ = window.update(cx, |_, window, _| {
                            #[cfg(target_os = "windows")]
                            platform::win32::reveal(window);
                            #[cfg(not(target_os = "windows"))]
                            window.activate_window();
                        });
                    }
                });
            }
        })
        .detach();
        cx.activate(true);
    });
}
