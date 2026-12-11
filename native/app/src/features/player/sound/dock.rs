//! The Sound card on the window's right edge, a mirror of the sidebar card on the left. The
//! player's Sound button opens and closes it; it stays open while the rest of the app is used,
//! so the EQ and tempo can be tuned against whatever is playing. Opening it in a window too
//! narrow for it and a `PAGE_MIN` page widens the window (the root view does that); a window made
//! narrower after that keeps the card, full height, floating over the page's right edge.

use std::time::Duration;

use gpui_kit::{
    div, prelude::*, px, Context, ElementId, Entity, EventEmitter, IntoElement, ParentElement,
    Render, Styled, Window,
};

use super::{SoundEvent, SoundPanel};
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme;
use crate::widgets::motion::{self, Track};
use crate::widgets::surface;
use crate::window as frame;

/// The card's width; the EQ's band inspector needs about this much for its three steppers.
pub const CARD_WIDTH: f32 = 384.0;
/// The narrowest page the player's transport lays out in; below it the card floats.
pub const PAGE_MIN: f32 = 560.0;
/// The column's full width: the card and the inset to the window's right edge.
pub const COLUMN: f32 = CARD_WIDTH + theme::SIDEBAR_INSET;

/// Sent as the card opens or closes, so the root view can make room for it in the window.
pub enum DockEvent {
    Opened,
    Closed,
}

pub struct SoundDock {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    panel: Option<Entity<SoundPanel>>,
    /// The card playing its exit, with the close it belongs to.
    leaving: Option<(Entity<SoundPanel>, u64)>,
    closes: u64,
    /// Over the page rather than beside it; the root view sets it from the window's width.
    floating: bool,
    /// While the window grows or shrinks to make room for the card, the column is exactly the
    /// room gained so far, so the page beside it keeps its width; the root view sets it.
    following_window: Option<f32>,
}

impl EventEmitter<DockEvent> for SoundDock {}

impl SoundDock {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        // Settings can take the Sound tool away while the card is open.
        cx.observe(&library, |this, library, cx| {
            if !library.read(cx).shell().settings.appearance.tools.equalizer {
                this.close(cx);
            }
        })
        .detach();
        Self {
            library,
            playback,
            panel: None,
            leaving: None,
            closes: 0,
            floating: false,
            following_window: None,
        }
    }

    /// Set by the root view as it lays out, before the card draws in the same frame.
    pub fn set_floating(&mut self, floating: bool) {
        self.floating = floating;
    }

    /// Set by the root view as it lays out: the column's width while the window resizes for the
    /// card, or `None` for the card's own open and close.
    pub fn set_following_window(&mut self, width: Option<f32>) {
        self.following_window = width;
    }

    pub fn is_open(&self) -> bool {
        self.panel.is_some()
    }

    /// True while the Sound card is floating over the page (narrow window), so native layers
    /// fall back to GPUI paint and sit cleanly beneath it.
    pub fn is_floating_open(&self) -> bool {
        self.floating && (self.panel.is_some() || self.leaving.is_some())
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.panel.is_some() {
            self.close(cx);
            return;
        }
        let panel = cx.new(|cx| SoundPanel::new(self.library.clone(), self.playback.clone(), cx));
        cx.subscribe(&panel, |this, _, SoundEvent::Close, cx| this.close(cx))
            .detach();
        self.panel = Some(panel);
        cx.emit(DockEvent::Opened);
        cx.notify();
    }

    /// Closes the card, which stays drawn while it folds away.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.panel.take() else {
            return;
        };
        self.closes += 1;
        if motion::reduced(cx) {
            self.leaving = None;
            cx.emit(DockEvent::Closed);
            cx.notify();
            return;
        }
        let close = self.closes;
        self.leaving = Some((panel, close));
        cx.emit(DockEvent::Closed);
        let length = Duration::from_secs_f64(theme::curves::settle().length(0.0));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(length).await;
            let _ = this.update(cx, |this, cx| {
                if this.leaving.as_ref().is_some_and(|(_, at)| *at == close) {
                    this.leaving = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}

/// The card itself. Docked, it is styled like the sidebar's card: a tint over the window, a
/// hairline, `RADIUS_MD`. Floating, it is a solid panel with the overlay shadow, so the page under
/// it does not show through.
fn card(panel: Entity<SoundPanel>, floating: bool) -> gpui_kit::Div {
    let inner = frame::no_drag(div())
        .flex()
        .flex_col()
        .flex_none()
        .w(px(CARD_WIDTH))
        .h_full()
        .mr(px(theme::SIDEBAR_INSET))
        .overflow_hidden();
    let inner = if floating {
        surface::panel(inner).rounded(px(theme::RADIUS_MD))
    } else {
        inner
            .rounded(px(theme::RADIUS_MD))
            .border_1()
            .border_color(theme::hairline())
            .bg(theme::hover_tint())
    };
    div()
        .flex()
        .flex_none()
        .justify_end()
        .h_full()
        .pt(px(if cfg!(target_os = "windows") {
            frame::CAPTION_HEIGHT
        } else {
            theme::SIDEBAR_INSET
        }))
        .pb(px(theme::SIDEBAR_INSET))
        // Floating, the shadow needs room past the card's left edge.
        .when(floating, |column| column.pl(px(theme::SPACE_8)))
        .when(!floating, |column| column.overflow_hidden())
        .child(inner.child(panel))
}

impl Render for SoundDock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tracks = || {
            vec![
                Track::movement(theme::curves::settle()),
                Track::fade(theme::curves::quick()),
            ]
        };
        // The column opens from nothing, pushing the page aside, as the card fades in. While the
        // window resizes for it, the column follows the window instead.
        let floating = self.floating;
        let following = self.following_window;
        // Floating, the column also carries the shadow's room, so it opens to that width too.
        let column = if floating {
            COLUMN + theme::SPACE_8
        } else {
            COLUMN
        };
        if let Some(panel) = self.panel.clone() {
            if motion::reduced(cx) {
                return card(panel, floating)
                    .w(px(following.unwrap_or(column)))
                    .into_any_element();
            }
            return motion::together(
                card(panel, floating),
                "sound-dock-in",
                tracks(),
                cx,
                move |el, index, p| match index {
                    0 => el.w(px(following.unwrap_or(column * p))),
                    _ => el.opacity(p.clamp(0.0, 1.0)),
                },
            )
            .into_any_element();
        }
        if let Some((panel, close)) = self.leaving.clone() {
            return motion::together(
                card(panel, floating),
                ElementId::NamedInteger("sound-dock-out".into(), close),
                tracks(),
                cx,
                move |el, index, p| match index {
                    0 => el.w(px(following.unwrap_or(column * (1.0 - p)))),
                    _ => el.opacity(1.0 - p.clamp(0.0, 1.0)),
                },
            )
            .into_any_element();
        }
        div().into_any_element()
    }
}
