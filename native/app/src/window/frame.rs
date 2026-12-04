//! Native window chrome. Corners, controls and blur all come from the OS (see "Native over
//! hacks" in docs/gpui-rewrite.md); nothing here draws or masks a corner.

use gpui_kit::{
    point, px, size, App, Bounds, Div, InteractiveElement, MouseButton, Pixels, Styled,
    TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use playhead_model::paths::DataPaths;
use playhead_model::window_state::{
    WindowState, WorkArea, DEFAULT_HEIGHT, DEFAULT_WIDTH, MIN_HEIGHT, MIN_WIDTH,
};

use crate::theme;

fn work_area(bounds: Bounds<Pixels>) -> WorkArea {
    WorkArea {
        x: f64::from(f32::from(bounds.origin.x)),
        y: f64::from(f32::from(bounds.origin.y)),
        width: f64::from(f32::from(bounds.size.width)),
        height: f64::from(f32::from(bounds.size.height)),
    }
}

fn initial_bounds(paths: &DataPaths, cx: &App) -> WindowBounds {
    let saved = WindowState::read(&paths.window_state());
    let areas: Vec<WorkArea> = cx
        .displays()
        .iter()
        .map(|display| work_area(display.visible_bounds()))
        .collect();
    let primary = cx
        .primary_display()
        .map(|display| work_area(display.visible_bounds()));

    match (saved, primary) {
        (Some(state), Some(primary)) => {
            let fitted = state.fit_to(&areas, primary);
            let bounds = Bounds::new(
                point(px(fitted.x as f32), px(fitted.y as f32)),
                size(px(fitted.width as f32), px(fitted.height as f32)),
            );
            if fitted.maximized {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            }
        }
        _ => {
            let height = primary
                .map(|area| area.height.min(DEFAULT_HEIGHT))
                .unwrap_or(DEFAULT_HEIGHT);
            WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(DEFAULT_WIDTH as f32), px(height as f32)),
                cx,
            ))
        }
    }
}

fn background() -> WindowBackgroundAppearance {
    if cfg!(target_os = "windows") {
        WindowBackgroundAppearance::MicaBackdrop
    } else {
        WindowBackgroundAppearance::Blurred
    }
}

pub fn window_options(paths: &DataPaths, cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(initial_bounds(paths, cx)),
        titlebar: Some(TitlebarOptions {
            title: Some("Playhead".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(
                px(theme::TRAFFIC_LIGHT_X),
                px(theme::TRAFFIC_LIGHT_Y),
            )),
        }),
        window_background: background(),
        window_min_size: Some(size(px(MIN_WIDTH as f32), px(MIN_HEIGHT as f32))),
        app_id: Some("com.playhead.app".into()),
        ..Default::default()
    }
}

/// Marks a region as window chrome: dragging it moves the window and double-clicking it does
/// what the OS does for a title bar (zoom or minimise on macOS).
pub fn drag_region(element: Div) -> Div {
    element
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count >= 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
        .cursor_default()
}
