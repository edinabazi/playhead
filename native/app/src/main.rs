//! Playhead 1.0: the native app. Start-up only; everything else lives in its own module.

mod app;
mod assets;
mod features;
mod logging;
mod platform;
mod stores;
mod theme;
mod widgets;
mod window;

use gpui_kit::{App, AppContext};
use playhead_model::paths::DataPaths;

fn main() {
    logging::init();
    let paths = DataPaths::resolve();
    let application = gpui_kit::application().with_assets(assets::Assets);
    // Clicking the Dock icon brings the hidden window back, like Electron's `activate`.
    application.on_reopen(|cx| {
        cx.activate(true);
        if let Some(window) = cx.windows().first() {
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
    });
    // `playhead://` links only carry the SoundCloud sign-in callback, which arrives with M6.
    application.on_open_urls(|urls| log::info!("ignoring playhead:// links until M6: {urls:?}"));
    application.run(move |cx: &mut App| {
        gpui_kit::init(cx);
        if let Err(error) = theme::register(cx) {
            eprintln!("could not load bundled fonts: {error}");
        }
        app::bind_keys(cx);
        platform::menu::install(cx);
        platform::about::set_dock_icon();
        let options = window::window_options(&paths, cx);
        let paths = paths.clone();
        let main = cx
            .open_window(options, |window, cx| {
                cx.new(|cx| app::PlayheadApp::new(paths, window, cx))
            })
            .expect("the main window should open");
        let _ = main.update(cx, |_, window, cx| {
            window.on_window_should_close(cx, |_, cx| {
                platform::menu::close_window(cx);
                // On macOS the app hid itself; the window stays for the Dock to show again.
                !cfg!(target_os = "macos")
            });
        });
        cx.activate(true);
    });
}
