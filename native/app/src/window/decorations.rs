//! Window chrome for desktops that leave it to the app. GNOME on Wayland draws no title bar, so
//! GPUI reports `Decorations::Client` and the window would have no buttons and no edges to resize
//! by. There, and only there, this adds a resize border around the app and a minimise, maximise
//! and close cluster in the empty strip at the top right. Wherever the system draws the window
//! frame (macOS, Windows, X11, KDE and wlroots on Wayland) it changes nothing.

use std::cell::Cell;

use gpui_kit::{
    canvas, div, prelude::*, px, AnyElement, Bounds, CursorStyle, Decorations, HitboxBehavior,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, ResizeEdge, Size,
    StatefulInteractiveElement, Styled, Window,
};

use super::drag::no_drag;
use crate::theme;
use crate::widgets::icon::{icon, Icon};

/// The invisible border the pointer resizes the window from; also room for the window's shadow.
const RESIZE_INSET: f32 = 10.0;
const CAPTION_SIZE: f32 = 28.0;

thread_local! {
    /// Whether the pointer was over the resize border, to redraw (for the cursor) only when that
    /// changes rather than on every move.
    static AT_EDGE: Cell<bool> = const { Cell::new(false) };
}

/// Wraps the app's root. `captions` is false in the mini player, which has its own way back.
pub fn client_decorations(content: AnyElement, captions: bool, window: &mut Window) -> AnyElement {
    let Decorations::Client { tiling } = window.window_decorations() else {
        return content;
    };
    let inset = px(RESIZE_INSET);
    window.set_client_inset(inset);

    let framed = div()
        .relative()
        .size_full()
        .child(content)
        .when_some(captions.then(caption_buttons), |framed, buttons| {
            framed.child(buttons)
        })
        .when(!tiling.is_tiled(), |framed| {
            framed.shadow(vec![gpui_kit::BoxShadow::new(
                px(0.),
                px(0.),
                theme::alpha(gpui_kit::black(), 0.35),
            )
            .blur_radius(inset / 2.)])
        });

    div()
        .id("client-decorations")
        .size_full()
        .when(!tiling.top, |outer| outer.pt(inset))
        .when(!tiling.bottom, |outer| outer.pb(inset))
        .when(!tiling.left, |outer| outer.pl(inset))
        .when(!tiling.right, |outer| outer.pr(inset))
        .child(
            canvas(
                |_, window, _| {
                    window.insert_hitbox(
                        Bounds::new(Point::default(), window.viewport_size()),
                        HitboxBehavior::Normal,
                    )
                },
                move |_, hitbox, window, _| {
                    if let Some(edge) =
                        resize_edge(window.mouse_position(), inset, window.viewport_size())
                    {
                        window.set_cursor_style(cursor(edge), &hitbox);
                    }
                },
            )
            .size_full()
            .absolute(),
        )
        .on_mouse_move(move |event, window, _| {
            let at_edge = resize_edge(event.position, inset, window.viewport_size()).is_some();
            if AT_EDGE.replace(at_edge) != at_edge {
                window.refresh();
            }
        })
        .on_mouse_down(MouseButton::Left, move |event, window, _| {
            if let Some(edge) = resize_edge(event.position, inset, window.viewport_size()) {
                window.start_window_resize(edge);
            }
        })
        .child(framed)
        .into_any_element()
}

/// Minimise, maximise (or restore) and close, at the window's top right.
fn caption_buttons() -> impl IntoElement {
    let minimize = div().w(px(10.0)).h(px(1.5)).bg(theme::ink());
    let maximize = div().size(px(9.0)).border_1().border_color(theme::ink());
    no_drag(div())
        .absolute()
        .top_0()
        .right(px(theme::SPACE_3))
        .h(px(CAPTION_SIZE))
        .flex()
        .items_center()
        .gap(px(theme::SPACE_1))
        .child(caption("caption-minimize", minimize, |window, _| {
            window.minimize_window()
        }))
        .child(caption("caption-maximize", maximize, |window, _| {
            window.zoom_window()
        }))
        .child(caption(
            "caption-close",
            icon(Icon::X, 14.0, theme::ink()),
            // The same path as the window's own close: saves its frame and quits (Linux cannot
            // hide a window into a tray).
            |window, cx| crate::platform::menu::close_window(Some(window), cx),
        ))
}

fn caption(
    id: &'static str,
    glyph: impl IntoElement,
    act: impl Fn(&mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(CAPTION_SIZE - 4.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(|style| style.bg(theme::hover_tint()))
        .child(glyph)
        .on_click(move |_, window, cx| act(window, cx))
}

fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// Which edge or corner of the border `pos` is on, if any.
fn resize_edge(pos: Point<Pixels>, inset: Pixels, size: Size<Pixels>) -> Option<ResizeEdge> {
    let top = pos.y < inset;
    let bottom = pos.y > size.height - inset;
    let left = pos.x < inset;
    let right = pos.x > size.width - inset;
    Some(match (top, bottom, left, right) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Top,
        (_, true, ..) => ResizeEdge::Bottom,
        (_, _, true, _) => ResizeEdge::Left,
        (_, _, _, true) => ResizeEdge::Right,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, size};

    #[test]
    fn edges_and_corners_come_from_the_border_only() {
        let area = size(px(800.), px(600.));
        let inset = px(10.);
        let at = |x: f32, y: f32| resize_edge(point(px(x), px(y)), inset, area);
        assert_eq!(at(400., 300.), None);
        assert_eq!(at(2., 2.), Some(ResizeEdge::TopLeft));
        assert_eq!(at(798., 598.), Some(ResizeEdge::BottomRight));
        assert_eq!(at(400., 3.), Some(ResizeEdge::Top));
        assert_eq!(at(795., 300.), Some(ResizeEdge::Right));
    }
}
