//! Making room in the window for the Sound card: opening it in a window too narrow to dock it
//! widens the window, and closing it gives the width back if the window was not resized since.
//! While the window resizes, the card's column is exactly the room gained, so the page beside it
//! keeps its width and nothing reflows. A window made narrower while the card is open keeps it,
//! floating over the page.

use std::time::{Duration, Instant};

use gpui_kit::{px, size, Context, Entity, Window};

use super::PlayheadApp;
use crate::features::player::{sound_dock, DockEvent, SoundDock};
use crate::theme;
use crate::window as frame;

/// The root's drop-target border, on both sides.
const ROOT_BORDER: f32 = 4.0;

impl PlayheadApp {
    /// The narrowest window that docks the Sound card beside a `PAGE_MIN` page.
    pub(super) fn sound_dock_width(&self) -> f32 {
        self.sidebar_width + sound_dock::COLUMN + sound_dock::PAGE_MIN + ROOT_BORDER
    }

    /// The card's layout this frame: `(floating, following_window)`. Asks for frames while the
    /// window is still resizing for the card.
    pub(super) fn sound_dock_layout(&mut self, window: &mut Window) -> (bool, Option<f32>) {
        let width = f32::from(window.viewport_size().width);
        if let Some((base, until)) = self.sound_resize {
            if Instant::now() < until {
                window.request_animation_frame();
                let room = (width - base).clamp(0.0, sound_dock::COLUMN);
                return (false, Some(room));
            }
            self.sound_resize = None;
        }
        (width < self.sound_dock_width(), None)
    }

    /// Resizes the window to `target`, with the card's column following it from `base`, the
    /// window's width without the card.
    fn resize_for_sound(
        &mut self,
        base: f32,
        target: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let animate = !crate::widgets::motion::reduced(cx);
        let length = if animate {
            theme::curves::settle().length(0.0)
        } else {
            0.0
        };
        // A little past the animation, for its last frame to land.
        self.sound_resize = Some((
            base,
            Instant::now() + Duration::from_secs_f64(length + 0.08),
        ));
        let height = window.viewport_size().height;
        frame::resize_animated(window, size(px(target), height), animate);
        cx.notify();
    }

    pub(super) fn on_sound_dock(
        &mut self,
        _: &Entity<SoundDock>,
        event: &DockEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mini_player {
            return;
        }
        let width = f32::from(window.viewport_size().width);
        match event {
            DockEvent::Opened => {
                let needed = self.sound_dock_width().ceil();
                if width + 0.5 < needed {
                    // Grow by the card's whole column, so the page keeps its width; a page
                    // already under `PAGE_MIN` grows to it.
                    let target = (width + sound_dock::COLUMN).max(needed).ceil();
                    self.widened_for_sound = Some((width, target));
                    self.resize_for_sound(width, target, window, cx);
                }
            }
            DockEvent::Closed => {
                // Only a window still at the width it was given: one the user resized keeps
                // their size. (A screen too narrow for the full width also keeps it.)
                if let Some((before, given)) = self.widened_for_sound.take() {
                    if (width - given).abs() < 2.0 {
                        self.resize_for_sound(before, before, window, cx);
                    }
                }
            }
        }
    }
}
