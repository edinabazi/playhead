//! "How do you listen?": the four listener types as rows of a track list. Picking one loves it,
//! the way a track is loved; any number can be. On the upgrade the guessed ones say so.

use gpui_kit::{div, prelude::*, px, AnyElement, Context, IntoElement, ParentElement, SharedString, Styled};
use playhead_model::onboarding::{Flow, Listener};

use super::motion::rise;
use super::rows::{row, tile, Number, Row};
use super::{layout, nav, upgrade_flow, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};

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

fn heart(on: bool) -> impl IntoElement {
    div()
        .flex_none()
        .size(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .child(if on {
            icon(Icon::HeartFilled, 18.0, theme::brand())
        } else {
            icon(Icon::Heart, 18.0, theme::muted())
        })
}

pub fn screen(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let line = match this.flow {
        Flow::NewListener => upgrade_flow::ANY.to_string(),
        Flow::Upgrade => upgrade_flow::guess_line(&this.guessed, &this.stores.library, cx),
    };
    let rows = Listener::ALL.into_iter().enumerate().map(|(index, listener)| {
        let copy = copy(listener);
        let on = this.picked.contains(&listener);
        let guessed = this.guessed.contains(&listener);
        let end = div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_5))
            .when(guessed, |end| {
                end.child(div().text_style(TextStyle::Caption).text_color(theme::muted()).child("Guessed"))
            })
            .child(heart(on));
        rise(
            clock,
            0.12 + index as f32 * 0.05,
            row(Row {
                id: SharedString::from(format!("listener-{}", listener.id())),
                number: Number::Shown(index + 1),
                art: tile(copy.icon, on),
                title: copy.title.into(),
                line: Some(copy.line.into()),
                end: Some(end.into_any_element()),
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(listener, cx))),
        )
    });
    layout::page()
        .child(layout::screen(
            clock,
            layout::header(clock, Icon::Heart, "How do you listen?", Some(line.into())),
            div().max_w(px(layout::COLUMN)).children(rows),
        ))
        .child(nav::bar(this, cx))
        .into_any_element()
}
