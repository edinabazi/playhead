//! "How do you listen?": four cards, any number picked. Each says in plain words what it sets
//! up, and on the upgrade flow the guessed ones carry a tag.

use gpui_kit::{
    div, prelude::*, px, App, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    Window,
};
use playhead_model::onboarding::Listener;

use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, icon_stroke, Icon};
use crate::window::no_drag;

pub struct Copy {
    pub title: &'static str,
    pub line: &'static str,
    pub sets: &'static str,
    pub icon: Icon,
}

pub fn copy(listener: Listener) -> Copy {
    match listener {
        Listener::Casual => Copy {
            title: "I just want to listen",
            line: "Albums, playlists, shuffle. No fiddling.",
            sets: if cfg!(target_os = "macos") {
                "Sets up artist and album view, volume levelling, the menu bar player"
            } else {
                "Sets up artist and album view and volume levelling"
            },
            icon: Icon::Music,
        },
        Listener::Audiophile => Copy {
            title: "I'm picky about sound",
            line: "Lossless files, a proper DAC, nothing touching the signal.",
            sets: if cfg!(target_os = "macos") {
                "Sets up exclusive output, sample rate matching, level meters"
            } else {
                "Sets up level meters and turns volume levelling off"
            },
            icon: Icon::AudioWaveform,
        },
        Listener::Dj => Copy {
            title: "I DJ",
            line: "Digging, prepping sets, cueing up the next one.",
            sets: "Sets up hot cue and loop keys, Camelot keys, BPM and key columns",
            icon: Icon::Disc,
        },
        Listener::Collector => Copy {
            title: "I'm sorting a big collection",
            line: "Years of rips and downloads across a hundred folders.",
            sets: "Sets up folder view with subfolders, folder artwork, rescan on launch",
            icon: Icon::FolderSearch,
        },
    }
}

/// The 2×2 grid of cards. `toggle` flips one.
pub fn grid(
    picked: &[Listener],
    guessed: &[Listener],
    toggle: impl Fn(Listener, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    div()
        .mt(px(28.0))
        .grid()
        .grid_cols(2)
        .gap(px(14.0))
        .children(Listener::ALL.map(|listener| {
            let toggle = toggle.clone();
            card(listener, picked.contains(&listener), guessed.contains(&listener))
                .on_click(move |_, window, cx| toggle(listener, window, cx))
        }))
}

fn card(listener: Listener, on: bool, guessed: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let copy = copy(listener);
    let mark = div()
        .absolute()
        .top(px(16.0))
        .right(px(16.0))
        .size(px(20.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .map(|mark| {
            if on {
                mark.bg(theme::ink()).child(icon_stroke(Icon::Check, 12.0, theme::on_ink(), 2.5))
            } else {
                mark.border_1().border_color(theme::faint())
            }
        });
    let title = div()
        .flex()
        .items_center()
        .gap(px(theme::SPACE_4))
        .child(icon(copy.icon, 20.0, theme::ink()))
        .child(
            div()
                .text_style(TextStyle::Callout)
                .font_weight(FontWeight::SEMIBOLD)
                .child(copy.title),
        )
        .when(guessed, |title| {
            title.child(
                div()
                    .px(px(7.0))
                    .rounded_full()
                    .bg(theme::wash())
                    .text_size(px(11.5))
                    .line_height(px(18.0))
                    .child("Guessed"),
            )
        });
    no_drag(div())
        .id(SharedString::from(format!("listener-{}", listener.id())))
        .relative()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(18.0))
        .pb(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .cursor_pointer()
        .map(|card| {
            if on {
                card.border_color(theme::ink()).bg(theme::wash_tint())
            } else {
                card.border_color(theme::hairline())
                    .bg(theme::ground())
                    .hover(|card| card.border_color(theme::line_strong()))
            }
        })
        .child(mark)
        .child(title)
        .child(div().text_style(TextStyle::Footnote).child(copy.line))
        .child(
            div()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(copy.sets),
        )
}
