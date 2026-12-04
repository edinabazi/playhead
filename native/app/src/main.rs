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
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            if let Err(error) = theme::register(cx) {
                eprintln!("could not load bundled fonts: {error}");
            }
            app::bind_keys(cx);
            let options = window::window_options(&paths, cx);
            let paths = paths.clone();
            cx.open_window(options, |window, cx| {
                cx.new(|cx| app::PlayheadApp::new(paths, window, cx))
            })
            .expect("the main window should open");
            cx.activate(true);
        });
}
