//! The foot of every step: a quiet way back (or out, on the upgrade's welcome) on the left, a dot
//! per step in the middle, and the button that moves on at the right. The welcomes carry their
//! own button under the headline, so their foot has none.

use gpui_kit::{div, px, Context, Div, IntoElement, ParentElement, Styled};
use playhead_model::onboarding::Flow;

use super::motion::fade;
use super::Onboarding;
use crate::theme;
use crate::widgets::button::ButtonSize;
use crate::widgets::{Button, ButtonVariant};

pub const HEIGHT: f32 = 40.0;
/// The foot's distance from the window's bottom and sides.
pub const INSET: f32 = 36.0;
const DOT: f32 = 6.0;
const DOT_ON: f32 = 20.0;

/// The words on the button that moves on, and whether it's the step's main action. The music
/// step says plainly when moving on means skipping it.
fn action(this: &Onboarding, cx: &Context<Onboarding>) -> (&'static str, ButtonVariant) {
    let last = this.step + 1 >= this.steps();
    if last {
        return ("Start listening", ButtonVariant::Primary);
    }
    if this.flow == Flow::NewListener && this.step == 1 {
        let has_folders = !this.stores.library.read(cx).shell().folders.is_empty();
        if !has_folders && !this.stores.scan.read(cx).running() {
            return ("Skip for now", ButtonVariant::Secondary);
        }
    }
    ("Continue", ButtonVariant::Primary)
}

/// The button that moves on, for the step `this` is on.
pub fn next_button(this: &Onboarding, cx: &mut Context<Onboarding>) -> Button {
    let (label, variant) = action(this, cx);
    Button::new("onboarding-next", label)
        .variant(variant)
        .size(ButtonSize::Large)
        .on_click(cx.listener(|this, _, _, cx| this.next(cx)))
}

/// One dot per step; the current one is drawn longer, the ones done in ink.
fn dots(step: usize, count: usize) -> Div {
    div().flex().items_center().gap(px(theme::SPACE_3)).children((0..count).map(|index| {
        div()
            .h(px(DOT))
            .w(px(if index == step { DOT_ON } else { DOT }))
            .rounded_full()
            .bg(if index <= step { theme::ink() } else { theme::line_strong() })
    }))
}

pub fn footer(this: &Onboarding, cx: &mut Context<Onboarding>) -> impl IntoElement {
    let clock = this.clock(cx);
    let back = if this.step > 0 {
        Some(
            Button::new("onboarding-back", "Back")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Large)
                .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
        )
    } else if this.flow == Flow::Upgrade {
        Some(
            Button::new("onboarding-back", "Skip")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Large)
                .on_click(cx.listener(|this, _, _, cx| this.finish(cx))),
        )
    } else {
        None
    };
    let next = (this.step > 0).then(|| next_button(this, cx));
    div()
        .absolute()
        .left(px(INSET))
        .right(px(INSET))
        .bottom(px(INSET))
        .h(px(HEIGHT))
        .child(
            fade(
                clock,
                0.15,
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    // Each side takes the same room, so the dots sit in the window's middle.
                    .child(div().flex_1().flex().children(back))
                    .child(dots(this.step, this.steps()))
                    .child(div().flex_1().flex().justify_end().children(next)),
            )
            .size_full(),
        )
}
