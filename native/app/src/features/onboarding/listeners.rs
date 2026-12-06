//! "How do you listen?": the four listener types as cards, two by two. Any number can be picked;
//! a picked card fills and its check fills in. On the upgrade the guessed ones say so.

use gpui_kit::{div, prelude::*, px, AnyElement, Context, IntoElement, ParentElement, SharedString, Stateful, Styled, Div};
use playhead_model::onboarding::{Flow, Listener};

use super::motion::rise;
use super::{layout, nav, upgrade_flow, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, icon_stroke, Icon};
use crate::window::no_drag;

pub struct Copy {
    pub title: &'static str,
    pub line: &'static str,
    pub icon: Icon,
}

pub fn copy(listener: Listener) -> Copy {
    match listener {
        Listener::Casual => Copy { title: "I just want to listen", line: "Albums, playlists, shuffle", icon: Icon::Music },
        Listener::Audiophile => Copy { title: "I'm picky about sound", line: "Lossless files and a proper DAC", icon: Icon::AudioWaveform },
        Listener::Dj => Copy { title: "I DJ", line: "Hot cues, loops, keys and BPM", icon: Icon::Disc },
        Listener::Collector => Copy { title: "I'm sorting a big collection", line: "Years of rips across many folders", icon: Icon::FolderSearch },
    }
}

/// The check in a card's corner: an empty ring, or filled in ink with a tick.
fn check(on: bool) -> impl IntoElement {
    let size = 20.0;
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .map(|mark| {
            if on {
                mark.bg(theme::ink()).child(icon_stroke(Icon::Check, 12.0, theme::on_ink(), 3.0))
            } else {
                mark.border_1().border_color(theme::line_strong())
            }
        })
}

fn card(listener: Listener, on: bool, guessed: bool) -> Stateful<Div> {
    let copy = copy(listener);
    no_drag(div())
        .id(SharedString::from(format!("listener-{}", listener.id())))
        .p(px(theme::SPACE_7))
        .rounded(px(theme::RADIUS_MD + 2.0))
        .border_1()
        .cursor_pointer()
        .map(|card| {
            if on {
                card.bg(theme::wash_tint()).border_color(theme::line_strong())
            } else {
                card.border_color(theme::hairline()).hover(|card| card.bg(theme::hover_tint()))
            }
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SPACE_3))
                .child(icon(copy.icon, 20.0, if on { theme::ink() } else { theme::muted() }))
                .child(div().flex_1())
                .when(guessed, |top| {
                    top.child(div().text_style(TextStyle::Caption).text_color(theme::muted()).child("Guessed"))
                })
                .child(check(on)),
        )
        .child(div().mt(px(theme::SPACE_8)).text_style(TextStyle::BodyMedium).child(copy.title))
        .child(
            div()
                .mt(px(theme::SPACE_1))
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .child(copy.line),
        )
}

pub fn screen(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let line = match this.flow {
        Flow::NewListener => upgrade_flow::ANY.to_string(),
        Flow::Upgrade => upgrade_flow::guess_line(&this.guessed, &this.stores.library, cx),
    };
    let cards = Listener::ALL.into_iter().enumerate().map(|(index, listener)| {
        let on = this.picked.contains(&listener);
        let guessed = this.guessed.contains(&listener);
        rise(
            clock,
            0.12 + index as f32 * 0.05,
            card(listener, on, guessed).on_click(cx.listener(move |this, _, _, cx| this.toggle(listener, cx))),
        )
    });
    layout::page()
        .child(layout::screen(
            clock,
            layout::header(clock, Icon::User, "How do you listen?", Some(line.into())),
            div()
                .max_w(px(layout::COLUMN))
                .grid()
                .grid_cols(2)
                .gap(px(theme::SPACE_5))
                .children(cards),
        ))
        .child(nav::bar(this, cx))
        .into_any_element()
}
