//! The window under the menu bar icon: a borderless pop-up panel holding the pocket player on a
//! card. It hangs just below the icon, centred on it and kept on its screen, grows or shrinks to
//! fit the card (Up Next has zero to three rows), and closes when it loses focus or on Esc.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::{
    canvas, div, point, prelude::*, px, size, App, Bounds, Context, Entity, FocusHandle,
    IntoElement, KeyDownEvent, ParentElement, Render, Styled, Subscription, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use objc2_app_kit::NSWindow;
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::features::pocket::{Layout, PocketEvent, PocketPlayer};
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};

pub const WIDTH: f32 = 340.0;
/// How far below the menu bar the card hangs, and how close it may come to a screen edge.
const DROP: f64 = 6.0;
const EDGE: f64 = 8.0;
/// A first height to open at, before the card has been measured.
const FIRST_HEIGHT: f32 = 440.0;

pub struct Panel {
    pocket: Entity<PocketPlayer>,
    focus: FocusHandle,
    /// The icon's frame, in AppKit screen coordinates.
    anchor: NSRect,
    /// The height the window was last fitted to (shared with the card's measurement canvas).
    fitted: Rc<Cell<f32>>,
    /// When focus loss closed the panel, so the click on the icon that caused it doesn't reopen it.
    closed_at: Rc<Cell<Option<Instant>>>,
    _subscriptions: Vec<Subscription>,
}

pub type OnPocketEvent = Rc<dyn Fn(PocketEvent, &mut App)>;

pub fn open(
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    anchor: NSRect,
    closed_at: Rc<Cell<Option<Instant>>>,
    on_event: OnPocketEvent,
    cx: &mut App,
) -> Option<WindowHandle<Panel>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(WIDTH), px(FIRST_HEIGHT)),
        ))),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        let pocket = cx.new(|cx| PocketPlayer::new(library, playback, Layout::Panel, cx));
        cx.new(|cx| {
            let event_sub = cx.subscribe_in(&pocket, window, move |_, _, event, window, cx| {
                window.remove_window();
                on_event(*event, cx);
            });
            let activation = cx.observe_window_activation(window, |this: &mut Panel, window, _| {
                if !window.is_window_active() {
                    this.closed_at.set(Some(Instant::now()));
                    window.remove_window();
                }
            });
            let refit = cx.observe(&pocket, |_, _, cx| cx.notify());
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            place(window, anchor, FIRST_HEIGHT);
            Panel {
                pocket,
                focus,
                anchor,
                fitted: Rc::new(Cell::new(FIRST_HEIGHT)),
                closed_at,
                _subscriptions: vec![event_sub, activation, refit],
            }
        })
    })
    .ok()
}

/// Hangs the window below `anchor`, centred on it, within its screen's visible frame.
fn place(window: &Window, anchor: NSRect, height: f32) {
    if let Some(ns) = crate::window::native::ns_window(window) {
        place_ns(&ns, anchor, height);
    }
}

fn place_ns(ns: &NSWindow, anchor: NSRect, height: f32) {
    let (width, height) = (f64::from(WIDTH), f64::from(height));
    let mut x = anchor.origin.x + anchor.size.width / 2.0 - width / 2.0;
    if let Some(screen) = ns.screen() {
        let visible = screen.visibleFrame();
        x = x
            .min(visible.origin.x + visible.size.width - width - EDGE)
            .max(visible.origin.x + EDGE);
    }
    let top = anchor.origin.y - DROP;
    ns.setFrame_display(
        NSRect::new(NSPoint::new(x, top - height), NSSize::new(width, height)),
        true,
    );
    ns.setHasShadow(true);
    ns.invalidateShadow();
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let allow_native = !cx.has_active_drag();
        let native_host = crate::window::native_layers::host(window, cx);
        native_host.update(cx, |host, _| host.begin_frame(allow_native));
        let end_host = native_host;
        let anchor = self.anchor;
        let fitted = self.fitted.clone();
        let tooltips = crate::widgets::tooltip_host::layer(window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            }))
            .font_family(theme::sans_family())
            .text_style(TextStyle::Body)
            .text_color(theme::ink())
            .child(
                // `flex_none` stops flexbox from shrinking the card to the initial window height
                // before the window grows to match it, and measuring this borderless wrapper
                // includes the card's top and bottom borders.
                div()
                    .relative()
                    .flex_none()
                    .w(px(WIDTH))
                    .child(
                        div()
                            .w_full()
                            .rounded(px(theme::RADIUS_LG))
                            .border_1()
                            .border_color(theme::hairline())
                            .bg(theme::card())
                            .p(px(theme::SPACE_7))
                            .child(self.pocket.clone()),
                    )
                    .child(
                        canvas(
                            move |bounds, window, cx| {
                                let height = f32::from(bounds.size.height).ceil();
                                if height <= 0.0 || (height - fitted.get()).abs() <= 0.5 {
                                    return;
                                }
                                fitted.set(height);
                                // Resize outside `draw()` and outside any `App` borrow so AppKit's
                                // synchronous `setFrameSize:` resize callback can update GPUI's
                                // viewport and redraw cleanly at the new height.
                                window
                                    .spawn(cx, async move |cx| {
                                        let ns = cx
                                            .update(|window, _| {
                                                crate::window::native::ns_window(window)
                                            })
                                            .ok()
                                            .flatten();
                                        if let Some(ns) = ns {
                                            place_ns(&ns, anchor, height);
                                        }
                                        let _ = cx.update(|window, _| {
                                            window.refresh();
                                            window.on_next_frame(|window, _| {
                                                if let Some(ns) =
                                                    crate::window::native::ns_window(window)
                                                {
                                                    ns.invalidateShadow();
                                                }
                                            });
                                        });
                                    })
                                    .detach();
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
            .child(tooltips)
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, _, cx| {
                        end_host.update(cx, |host, _| host.end_frame());
                    },
                )
                .absolute()
                .size_0(),
            )
    }
}
