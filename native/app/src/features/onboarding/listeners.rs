//! "How do you listen?": the four listener types as rows, each saying what it sets up. Any number
//! can be picked, and a pick takes effect the moment it's made (see `Onboarding::toggle`).

use gpui_kit::{div, prelude::*, px, AnyElement, Context, Div, IntoElement, ParentElement, SharedString, Stateful, Styled};
use playhead_model::onboarding::Listener;

use super::motion::rise;
use super::{layout, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, icon_stroke, Icon};
use crate::window::no_drag;

pub struct Copy {
    pub title: &'static str,
    /// What picking it changes, in the words of the settings it sets.
    pub line: &'static str,
    pub icon: Icon,
}

pub fn copy(listener: Listener) -> Copy {
    match listener {
        Listener::Casual => Copy {
            title: "I just want to listen",
            line: if cfg!(target_os = "macos") {
                "Browse by artist and album, keep every track at the same volume, control it from the menu bar"
            } else {
                "Browse by artist and album, keep every track at the same volume"
            },
            icon: Icon::Music,
        },
        Listener::Audiophile => Copy {
            title: "Sound quality comes first",
            line: if playhead_core::coreaudio_hal::is_supported() {
                "Send every file to your DAC untouched and at its own sample rate, with level meters a click away"
            } else {
                "Leave every file untouched, with level meters a click away"
            },
            icon: Icon::AudioWaveform,
        },
        Listener::Dj => Copy {
            title: "I DJ",
            line: "Browse by folder, BPM and key in the track list, Camelot keys, hot cues on the number keys",
            icon: Icon::Disc,
        },
        Listener::Collector => Copy {
            title: "I have a big collection",
            line: "Browse by folder, show the cover in each folder, check for changes every launch",
            icon: Icon::FolderSearch,
        },
    }
}

/// The tick at a row's end: an empty ring, or filled in ink with a tick.
fn check(on: bool) -> impl IntoElement {
    div()
        .flex_none()
        .size(px(20.0))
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

fn choice(listener: Listener, on: bool) -> Stateful<Div> {
    let copy = copy(listener);
    no_drag(div())
        .id(SharedString::from(format!("listener-{}", listener.id())))
        .w_full()
        .px(px(theme::SPACE_7))
        .py(px(theme::SPACE_6))
        .rounded(px(theme::RADIUS_LG))
        .border_1()
        .flex()
        .items_center()
        .gap(px(theme::SPACE_6))
        .cursor_pointer()
        .map(|row| {
            if on {
                row.bg(theme::wash_tint()).border_color(theme::line_strong())
            } else {
                row.border_color(theme::hairline()).hover(|row| row.bg(theme::hover_tint()))
            }
        })
        .child(icon(copy.icon, 20.0, if on { theme::ink() } else { theme::muted() }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().text_style(TextStyle::BodyMedium).child(copy.title))
                .child(div().mt(px(theme::SPACE_1)).text_style(TextStyle::Footnote).text_color(theme::muted()).child(copy.line)),
        )
        .child(check(on))
}

pub fn screen(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let choices = Listener::ALL.into_iter().enumerate().map(|(index, listener)| {
        let on = this.picked.contains(&listener);
        rise(
            clock,
            0.12 + index as f32 * 0.05,
            choice(listener, on).on_click(cx.listener(move |this, _, _, cx| this.toggle(listener, cx))),
        )
        .w_full()
    });
    layout::page()
        .child(layout::screen(
            clock,
            "How do you listen?",
            "Pick any that fit and Playhead sets itself up to match. You can change all of it later in Settings.",
            layout::COLUMN,
            div().flex().flex_col().gap(px(theme::SPACE_4)).children(choices),
        ))
        .into_any_element()
}
