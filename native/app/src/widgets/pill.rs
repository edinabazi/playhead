//! The selected row's wash, for a list with one travelling selection (the sidebar, the Settings
//! categories). The selected row measures itself while it prepaints; the list reads that on its
//! next render and draws one pill under the rows, which glides when the selection moves
//! (`playhead_model::motion::Selection`).

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, prelude::*, px, AnyElement, App, Bounds, Pixels, Point, Styled, Window,
};
use playhead_model::motion::{Rect, Selection};

use crate::theme;
use crate::widgets::motion;

#[derive(Default)]
struct Measured {
    /// The rows' container, which the pill is drawn in.
    origin: Option<Point<Pixels>>,
    /// The selected row this frame, relative to `origin`.
    row: Option<(String, Rect)>,
    /// What the last render drew from, to notice when a row moves.
    seen: Option<(String, Rect)>,
}

/// Where the selected row is, shared between the rows that measure and the sidebar that draws.
#[derive(Clone, Default)]
pub struct PillProbe(Rc<RefCell<Measured>>);

impl PillProbe {
    /// An invisible child filling the rows' container, which measures it. It paints after every
    /// row has measured itself, and asks for another frame when the selected row is not where
    /// the pill was drawn from (moved, changed or gone).
    pub fn container(&self) -> AnyElement {
        let (probe, check) = (self.0.clone(), self.0.clone());
        canvas(
            move |bounds, _, _| probe.borrow_mut().origin = Some(bounds.origin),
            move |_, _, window, _| {
                let measured = check.borrow();
                if measured.row != measured.seen {
                    window.request_animation_frame();
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    /// An invisible child filling the selected row, which measures it.
    pub fn row(&self, key: String) -> AnyElement {
        let probe = self.0.clone();
        canvas(
            move |bounds, _, _| record(&probe, key, bounds),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    /// The row measured since the last render, which this render draws from.
    fn take(&self) -> Option<(String, Rect)> {
        let mut measured = self.0.borrow_mut();
        let row = measured.row.take();
        measured.seen = row.clone();
        row
    }
}

fn record(probe: &RefCell<Measured>, key: String, bounds: Bounds<Pixels>) {
    let mut measured = probe.borrow_mut();
    let Some(origin) = measured.origin else {
        return;
    };
    let rect = Rect {
        left: f64::from(f32::from(bounds.origin.x - origin.x)),
        top: f64::from(f32::from(bounds.origin.y - origin.y)),
        width: f64::from(f32::from(bounds.size.width)),
        height: f64::from(f32::from(bounds.size.height)),
    };
    measured.row = Some((key, rect));
}

/// The sidebar's pill: what it tracks and how it moves.
pub struct SelectionPill {
    probe: PillProbe,
    motion: Selection,
}

impl Default for SelectionPill {
    fn default() -> Self {
        Self {
            probe: PillProbe::default(),
            motion: Selection::new(theme::curves::glide(), theme::curves::quick()),
        }
    }
}

impl SelectionPill {
    pub fn probe(&self) -> PillProbe {
        self.probe.clone()
    }

    /// The pill under the rows, positioned in their container; asks for frames while it moves.
    pub fn render(&mut self, now: f64, window: &mut Window, cx: &App) -> Option<AnyElement> {
        let row = self.probe.take();
        self.motion.track(
            row.as_ref().map(|(key, rect)| (key.as_str(), *rect)),
            now,
            motion::reduced(cx),
        );
        if self.motion.is_animating(now) {
            window.request_animation_frame();
        }
        let (rect, opacity) = self.motion.frame(now)?;
        Some(
            div()
                .absolute()
                .left(px(rect.left as f32))
                .top(px(rect.top as f32))
                .w(px(rect.width as f32))
                .h(px(rect.height as f32))
                .rounded(px(theme::RADIUS_SM))
                .bg(theme::wash_tint())
                .opacity(opacity as f32)
                .into_any_element(),
        )
    }
}
