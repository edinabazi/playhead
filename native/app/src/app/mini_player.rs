//! The mini player: the main window shrunk to the pocket player, at one fixed size. The traffic
//! lights hide (⌘W still closes) and the whole card drags the window; the button in its corner,
//! or ⇧⌘M, gives the window back at the size it had.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{div, px, size, Context, ElementId, IntoElement, ParentElement, Styled, Window};

use super::PlayheadApp;
use crate::theme;
use crate::widgets::motion::{self, Track};
use crate::widgets::{Icon, IconButton};
use crate::window::{self as frame, native};

/// The window in mini mode: the card's padding around the pocket player's natural height.
const WIDTH: f32 = 400.0;
const HEIGHT: f32 = 288.0;
const PADDING: f32 = theme::SPACE_8;
/// The expand button, in the card's top-right corner.
const EXPAND: f32 = 26.0;
const EXPAND_ICON: f32 = 13.0;
const EXPAND_INSET: f32 = theme::SPACE_3;

impl PlayheadApp {
    pub(super) fn toggle_mini_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let animate = !motion::reduced(cx);
        let mini = !self.mini_player;
        self.set_mini_player(mini, animate, window, cx);
        if let Err(error) = super::RuntimeState::update(&self.paths.native_runtime(), |rt| {
            rt.mini_player = mini;
        }) {
            log::warn!("could not save mini player mode: {error}");
        }
        if let Ok(views) = &self.views {
            crate::telemetry::track(
                &views.library,
                "mini_player_toggled",
                crate::telemetry::props([("open", serde_json::Value::Bool(self.mini_player))]),
                cx,
            );
        }
        cx.notify();
    }

    pub(super) fn set_mini_player(
        &mut self,
        mini: bool,
        animate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mini_player = mini;
        self.mini_anim_gen = self.mini_anim_gen.wrapping_add(1);
        if !mini {
            native::set_traffic_lights_hidden(window, false);
            native::set_resizable(window, true);
            native::set_floating(window, false);
            if let Some(prev) = self.full_size_before_mini.take() {
                frame::resize_animated(window, prev, animate);
            }
        } else {
            self.full_size_before_mini = Some(window.viewport_size());
            native::set_traffic_lights_hidden(window, true);
            native::set_resizable(window, false);
            native::set_floating(window, self.mini_player_on_top(cx));
            frame::resize_animated(window, size(px(WIDTH), px(HEIGHT)), animate);
        }
        if let Ok(views) = &self.views {
            views
                .pocket
                .update(cx, |pocket, cx| pocket.set_visible(mini, cx));
        }
    }

    /// The root in mini mode.
    pub(super) fn mini_layout<E: ParentElement + Styled>(
        &self,
        root: E,
        cx: &mut Context<Self>,
    ) -> E {
        let Ok(views) = &self.views else {
            return root;
        };
        let body = if motion::reduced(cx) {
            div().relative().child(views.pocket.clone()).into_any_element()
        } else {
            motion::together(
                div().relative().child(views.pocket.clone()),
                ElementId::NamedInteger("mini-player-in".into(), self.mini_anim_gen),
                vec![
                    Track::movement(theme::curves::settle()),
                    Track::fade(theme::curves::quick()),
                ],
                cx,
                |el, index, p| match index {
                    0 => el.top(px(8.0 * (1.0 - p))),
                    _ => el.opacity(p.clamp(0.0, 1.0)),
                },
            )
            .into_any_element()
        };
        let expand = frame::no_drag(div())
            .absolute()
            .top(px(EXPAND_INSET))
            .right(px(EXPAND_INSET))
            .child(
                IconButton::new("exit-mini-player", Icon::Maximize2)
                    .size(EXPAND)
                    .icon_size(EXPAND_ICON)
                    .tooltip(if cfg!(target_os = "macos") {
                        "Full Window (⇧⌘M)"
                    } else {
                        "Full Window (Ctrl+Shift+M)"
                    })
                    .on_click(
                        cx.listener(|this, _, window, cx| this.toggle_mini_player(window, cx)),
                    ),
            );
        root.child(
            frame::drag_region(div())
                .relative()
                .size_full()
                .p(px(PADDING))
                .child(body)
                // Windows moves a window only from a native caption: the empty top padding,
                // short of the expand button.
                .when(cfg!(target_os = "windows"), |card| {
                    card.child(
                        frame::caption_strip(div())
                            .absolute()
                            .top_0()
                            .left_0()
                            .right(px(EXPAND_INSET + EXPAND))
                            .h(px(PADDING)),
                    )
                })
                .child(expand),
        )
    }
}
