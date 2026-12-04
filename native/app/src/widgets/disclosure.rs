//! `SidebarDisclosure.tsx`: a body that opens and closes by animating its real height, so the
//! rows below move with it. GPUI cannot animate to `auto`, so the body's height is measured each
//! frame and the clip animates to it. Nothing animates on first paint, and a closing body keeps
//! its rows until it has shut.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, Animation, AnimationExt, AnyElement, App, ElementId, IntoElement,
    SharedString, Styled,
};
use playhead_model::motion::{CubicBezier, Transition};

use super::motion;

/// `{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }`.
const LENGTH: f64 = 0.18;

/// One disclosure's last toggle and its body's measured height, kept by the owning view.
#[derive(Clone, Default)]
pub struct Disclosure {
    toggle: Option<(u64, f64)>,
    height: Rc<Cell<f32>>,
}

impl Disclosure {
    /// Call when `open` flips, so the next render animates.
    pub fn toggled(&mut self) {
        let count = self.toggle.map_or(0, |(count, _)| count) + 1;
        self.toggle = Some((count, motion::now()));
    }

    fn animating(&self) -> Option<u64> {
        self.toggle
            .filter(|(_, at)| motion::now() - at < LENGTH)
            .map(|(count, _)| count)
    }

    /// The body, or nothing while it is shut.
    pub fn render(
        &self,
        id: impl Into<SharedString>,
        open: bool,
        body: impl IntoElement,
        cx: &App,
    ) -> Option<AnyElement> {
        let animating = self.animating();
        if !open && animating.is_none() {
            return None;
        }
        let measured = self.height.clone();
        let clip = div()
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_children_prepainted(move |children, _, _| {
                if let Some(body) = children.first() {
                    measured.set(f32::from(body.size.height));
                }
            })
            .child(div().flex_none().child(body));
        let Some(count) = animating else {
            return Some(clip.into_any_element());
        };
        let animation = if motion::reduced(cx) {
            Animation::new(std::time::Duration::from_millis(1))
        } else {
            motion::animation(Transition::tween(LENGTH, CubicBezier(0.22, 1.0, 0.36, 1.0)))
        };
        let height = self.height.clone();
        Some(
            clip.with_animation(
                ElementId::NamedInteger(id.into(), count),
                animation,
                move |clip, p| {
                    let shown = if open { p } else { 1.0 - p };
                    clip.h(px(height.get() * shown))
                },
            )
            .into_any_element(),
        )
    }
}
