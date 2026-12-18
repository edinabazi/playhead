//! Saves the window frame to `window-state.json` a moment after it stops changing, like Electron.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{Context, Task, WindowBounds};
use playhead_model::window_state::WindowState;

const SAVE_DELAY: Duration = Duration::from_millis(250);

pub fn frame_of(bounds: WindowBounds) -> WindowState {
    let (rect, maximized) = match bounds {
        WindowBounds::Windowed(rect) => (rect, false),
        WindowBounds::Maximized(rect) | WindowBounds::Fullscreen(rect) => (rect, true),
    };
    WindowState {
        x: f64::from(f32::from(rect.origin.x)),
        y: f64::from(f32::from(rect.origin.y)),
        width: f64::from(f32::from(rect.size.width)),
        height: f64::from(f32::from(rect.size.height)),
        maximized,
    }
}

/// Writes `state` after a short delay. Dropping the returned task cancels the write, so keeping
/// only the latest task debounces bursts of resize and move events.
pub fn save_later<V: 'static>(path: PathBuf, state: WindowState, cx: &mut Context<V>) -> Task<()> {
    cx.spawn(async move |_, cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        if let Err(error) = state.write(&path) {
            log::warn!("could not save the window frame: {error}");
        }
    })
}
