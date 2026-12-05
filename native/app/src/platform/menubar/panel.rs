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
    /// The card's height last frame, and the height the window was last fitted to.
    measured: Rc<Cell<f32>>,
    fitted: f32,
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
                measured: Rc::default(),
                fitted: FIRST_HEIGHT,
                closed_at,
                _subscriptions: vec![event_sub, activation, refit],
            }
        })
    })
    .ok()
}

/// Hangs the window below `anchor`, centred on it, within its screen's visible frame.
fn place(window: &Window, anchor: NSRect, height: f32) {
    let Some(ns) = crate::window::native::ns_window(window) else {
        return;
    };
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
        // The card is measured as it paints, so a change shows up a frame later: fit the
        // window to it then, and draw once more at the new size.
        let measured = self.measured.get();
        if measured <= 0.0 {
            window.request_animation_frame();
        } else if (measured - self.fitted).abs() > 0.5 {
            self.fitted = measured;
            place(window, self.anchor, measured);
            window.refresh();
        }
        let measure = self.measured.clone();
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
                div()
                    .relative()
                    .w(px(WIDTH))
                    .rounded(px(theme::RADIUS_LG))
                    .border_1()
                    .border_color(theme::hairline())
                    .bg(theme::card())
                    .p(px(theme::SPACE_7))
                    .child(self.pocket.clone())
                    .child(
                        canvas(
                            move |bounds, _, _| measure.set(f32::from(bounds.size.height)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
    }
}
