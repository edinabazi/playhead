//! The controls above the strip, like the player's transport: a quiet Back (or Skip on the
//! upgrade's first step) on the left, and on the right what's up next beside a round ink button
//! that moves on. On the last step the button plays.

use gpui_kit::{div, prelude::*, px, Context, Div, IntoElement, ParentElement, Styled};
use playhead_model::onboarding::Flow;

use super::motion::fade;
use super::{strip, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::button::ButtonSize;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::{Button, ButtonVariant};
use crate::window::no_drag;

pub const HEIGHT: f32 = 48.0;

/// The bar for the step `this` is on.
pub fn bar(this: &Onboarding, cx: &mut Context<Onboarding>) -> Div {
    let clock = this.clock(cx);
    let steps = this.steps();
    let last = this.step + 1 >= steps.len();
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
    let (caption, label) = if last {
        (None, "Start listening")
    } else {
        (Some("Up next"), steps[this.step + 1])
    };
    let button = no_drag(div())
        .id("onboarding-next")
        .flex_none()
        .size(px(HEIGHT))
        .rounded_full()
        .bg(theme::ink())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|button| button.opacity(0.9))
        .active(|button| button.opacity(0.75))
        .on_click(cx.listener(|this, _, _, cx| this.next(cx)))
        .child(if last {
            icon(Icon::PlayFilled, 22.0, theme::on_ink()).into_any_element()
        } else {
            icon(Icon::ArrowRight, 22.0, theme::on_ink()).into_any_element()
        });
    let next = div()
        .flex()
        .items_center()
        .gap(px(theme::SPACE_6))
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .children(caption.map(|caption| {
                    div().text_style(TextStyle::Caption).text_color(theme::muted()).child(caption)
                }))
                .child(div().text_style(TextStyle::BodyMedium).child(label)),
        )
        .child(button);
    div()
        .absolute()
        .left(px(strip::SIDE - theme::SPACE_5))
        .right(px(strip::SIDE))
        .bottom(px(strip::HEIGHT + theme::SPACE_9))
        .h(px(HEIGHT))
        .child(
            fade(
                clock,
                0.2,
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().children(back))
                    .child(next),
            )
            .size_full(),
        )
}
