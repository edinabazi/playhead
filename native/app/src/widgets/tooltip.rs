//! `tooltip.tsx`: a dark pill beside its trigger (above by default), shown 200 ms after the
//! pointer arrives, kept 16 px inside the window, and sliding 3 px into place as it fades in
//! on spring 520/36/0.72. GPUI places tooltips at the pointer, so the pill is anchored to the
//! trigger's bounds instead; it leaves at once (GPUI drops it) and without the 0.96 scale.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    anchored, canvas, div, point, prelude::*, px, Anchor, AnimationExt, AnyView, Bounds, BoxShadow,
    Context, Hsla, IntoElement, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use playhead_model::motion::Transition;

use super::motion;
use crate::theme;

const DELAY: Duration = Duration::from_millis(200);
const MARGIN: f32 = 16.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Top,
    Bottom,
}

struct TooltipView {
    text: SharedString,
    side: Side,
    offset: f32,
    trigger: Bounds<Pixels>,
}

impl Render for TooltipView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let trigger = self.trigger;
        let (anchor, at, rise) = match self.side {
            Side::Top => (
                Anchor::BottomCenter,
                point(trigger.center().x, trigger.top() - px(self.offset)),
                3.0,
            ),
            Side::Bottom => (
                Anchor::TopCenter,
                point(trigger.center().x, trigger.bottom() + px(self.offset)),
                -3.0,
            ),
        };
        let spring = Transition::physics(520.0, 36.0, 0.72);
        let pill = div()
            .relative()
            .whitespace_nowrap()
            .rounded_full()
            .border_1()
            .border_color(theme::white(0.10))
            .bg(Hsla::from(gpui_kit::rgba(0x0a0a0af0)))
            .px(px(10.0))
            .py(px(6.0))
            .text_size(px(11.0))
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .line_height(px(11.0))
            .text_color(theme::foreground())
            .font_family(theme::sans_family())
            .shadow(vec![BoxShadow::new(px(0.0), px(25.0), theme::black(0.25))
                .blur_radius(px(50.0))
                .spread_radius(px(-12.0))])
            .child(self.text.clone())
            .with_animations(
                "tooltip-in",
                vec![motion::movement(spring, cx), motion::animation(spring)],
                move |pill, index, p| match index {
                    0 => pill.top(px(rise * (1.0 - p))),
                    _ => pill.opacity(p.clamp(0.0, 1.0)),
                },
            );
        anchored()
            .position(at)
            .anchor(anchor)
            .snap_to_window_with_margin(px(MARGIN))
            .child(pill)
    }
}

/// Gives `element` a tooltip `offset` px off its `side`. The element must not already have
/// children that depend on being first; a measuring layer is added behind them.
pub fn tooltip<E>(element: E, text: impl Into<SharedString>, side: Side, offset: f32) -> E
where
    E: StatefulInteractiveElement + ParentElement + Styled,
{
    let text = text.into();
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = bounds.clone();
    element
        .child(
            canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .tooltip(move |_, cx| -> AnyView {
            let (text, trigger) = (text.clone(), bounds.get());
            cx.new(|_| TooltipView {
                text,
                side,
                offset,
                trigger,
            })
            .into()
        })
        .tooltip_show_delay(DELAY)
}
