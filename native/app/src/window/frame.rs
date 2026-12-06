//! Native window chrome. Corners, controls and blur all come from the OS (see "Native over
//! hacks" in docs/gpui-rewrite.md); nothing here draws or masks a corner.

use gpui_kit::{
    point, px, size, App, Bounds, Pixels, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowOptions,
};
use playhead_model::paths::DataPaths;
use playhead_model::window_state::{WindowState, WorkArea, DEFAULT_HEIGHT, DEFAULT_WIDTH};

/// Minimum window dimensions that allow Mini-Player mode (`440 × 236`).
const MINI_MIN_WIDTH: f32 = 420.0;
const MINI_MIN_HEIGHT: f32 = 220.0;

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
            // The page reaches the top edge on macOS (under the traffic lights) and on Windows
            // (under caption buttons the app paints as native caption areas, see
            // `decorations`). Linux keeps whatever title bar its desktop draws.
            appears_transparent: cfg!(any(target_os = "macos", target_os = "windows")),
            traffic_light_position: Some(point(
                px(theme::TRAFFIC_LIGHT_X),
                px(theme::TRAFFIC_LIGHT_Y),
            )),
        }),
        window_background: background(),
        window_min_size: Some(size(px(MINI_MIN_WIDTH), px(MINI_MIN_HEIGHT))),
        // Linux only (Wayland app id, X11 WM_CLASS): it must match `playhead.desktop` and its
        // `StartupWMClass` for the dock to show the app's icon and group its windows.
        app_id: Some("playhead".into()),
        ..Default::default()
    }
}

/// Smoothly animates the window to `target` (keeping the top-left corner pinned so traffic lights
/// stay anchored) using macOS's non-blocking `NSAnimationContext`, or resizes immediately when
/// `animate` is false (Reduce Motion) or on non-macOS platforms.
pub fn resize_animated(
    window: &mut gpui_kit::Window,
    target: gpui_kit::Size<Pixels>,
    animate: bool,
) {
    #[cfg(target_os = "macos")]
    {
        if animate {
            use objc2::rc::Retained;
            use objc2::runtime::{AnyClass, AnyObject, Bool};
            use objc2::{msg_send, MainThreadMarker};
            use objc2_foundation::{NSPoint, NSRect, NSSize};

            if let Some(mtm) = MainThreadMarker::new() {
                let _ = mtm;
                if let Some(ns_win) = super::native::ns_window(window) {
                    let current = ns_win.frame();
                    let new_w = f64::from(f32::from(target.width));
                    let new_h = f64::from(f32::from(target.height));
                    // Keep the top-left corner fixed in AppKit's bottom-left screen coordinates,
                    // unless that would push the window past its screen's right edge: then it
                    // moves left, as far as the screen's left edge.
                    let top = current.origin.y + current.size.height;
                    let mut x = current.origin.x;
                    let mut new_w = new_w;
                    if let Some(screen) = ns_win.screen() {
                        let visible = screen.visibleFrame();
                        new_w = new_w.min(visible.size.width);
                        let right = visible.origin.x + visible.size.width;
                        x = x.min(right - new_w).max(visible.origin.x);
                    }
                    let rect = NSRect::new(NSPoint::new(x, top - new_h), NSSize::new(new_w, new_h));
                    pin_contents(&ns_win, new_h == current.size.height);
                    if let Some(ctx_cls) = AnyClass::get(c"NSAnimationContext") {
                        let duration = crate::theme::curves::settle().length(0.0);
                        // SAFETY: Documented non-blocking AppKit animator API on the main thread.
                        unsafe {
                            let _: () = msg_send![ctx_cls, beginGrouping];
                            let ctx: Retained<AnyObject> = msg_send![ctx_cls, currentContext];
                            let _: () = msg_send![&ctx, setDuration: duration];
                            let _: () = msg_send![&ctx, setAllowsImplicitAnimation: Bool::YES];
                            let animator: Retained<AnyObject> = msg_send![&ns_win, animator];
                            let _: () = msg_send![&animator, setFrame: rect, display: Bool::YES];
                            let _: () = msg_send![ctx_cls, endGrouping];
                        }
                        return;
                    }
                }
            }
        }
    }
    let _ = animate;
    window.resize(target);
}

/// While AppKit animates the window's frame, a step can reach the screen before GPUI has drawn
/// at the new size, and the Metal layer then stretches its last frame to fill the window: the
/// page seems to jump sideways for a frame. When only the width changes, `left` pins that frame
/// at its own size to the left edge instead, where the page stays put anyway; any other resize
/// keeps AppKit's default stretch.
#[cfg(target_os = "macos")]
fn pin_contents(ns_win: &objc2_app_kit::NSWindow, width_only: bool) {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::NSString;

    let Some(metal) = AnyClass::get(c"CAMetalLayer") else {
        return;
    };
    let Some(content) = ns_win.contentView() else {
        return;
    };
    let gravity = NSString::from_str(if width_only { "left" } else { "resize" });
    for view in content.subviews().iter() {
        // SAFETY: Plain AppKit / Core Animation getters and a setter on the main thread.
        unsafe {
            let layer: *mut AnyObject = msg_send![&*view, layer];
            if layer.is_null() {
                continue;
            }
            let is_metal: Bool = msg_send![layer, isKindOfClass: metal];
            if is_metal.as_bool() {
                let _: () = msg_send![layer, setContentsGravity: &*gravity];
            }
        }
    }
}
