//! "How do you listen?": four cards, any number picked. Each says in plain words what it sets
//! up, and on the upgrade flow the guessed ones carry a tag.

use gpui_kit::{
    div, prelude::*, px, App, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    Window,
};
use playhead_model::onboarding::Listener;

use super::motion::{rise, Clock};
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

/// The 2×2 grid of cards, rising in one after another. `toggle` flips one.
pub fn grid(
    clock: Clock,
    picked: &[Listener],
    guessed: &[Listener],
    toggle: impl Fn(Listener, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    div()
        .mt(px(32.0))
        .grid()
        .grid_cols(2)
        .gap(px(14.0))
        .children(Listener::ALL.into_iter().enumerate().map(|(index, listener)| {
            let toggle = toggle.clone();
            let card = card(listener, picked.contains(&listener), guessed.contains(&listener))
                .on_click(move |_, window, cx| toggle(listener, window, cx));
            rise(clock, 0.14 + index as f32 * 0.06, card)
        }))
}

fn card(listener: Listener, on: bool, guessed: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let copy = copy(listener);
    let mark = div()
        .flex_none()
        .size(px(22.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .map(|mark| {
            if on {
                mark.bg(theme::brand()).child(icon_stroke(Icon::Check, 13.0, theme::on_brand(), 2.8))
            } else {
                mark.border_1().border_color(theme::line_strong())
            }
        });
    let tile = div()
        .flex_none()
        .size(px(44.0))
        .rounded(px(12.0))
        .flex()
        .items_center()
        .justify_center()
        .map(|tile| {
            if on {
                tile.bg(theme::brand()).child(icon(copy.icon, 22.0, theme::on_brand()))
            } else {
                tile.bg(theme::wash()).child(icon(copy.icon, 22.0, theme::ink()))
            }
        });
    let top = div()
        .flex()
        .items_start()
        .justify_between()
        .child(tile)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .when(guessed, |row| {
                    row.child(
                        div()
                            .px(px(8.0))
                            .rounded_full()
                            .border_1()
                            .border_color(theme::brand())
                            .text_color(theme::brand())
                            .text_size(px(11.5))
                            .line_height(px(19.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child("My guess"),
                    )
                })
                .child(mark),
        );
    no_drag(div())
        .id(SharedString::from(format!("listener-{}", listener.id())))
        .h_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(20.0))
        .rounded(px(16.0))
        .border_1()
        .cursor_pointer()
        .map(|card| {
            if on {
                card.border_color(theme::brand()).bg(theme::wash_tint())
            } else {
                card.border_color(theme::hairline())
                    .bg(theme::ground())
                    .hover(|card| card.border_color(theme::line_strong()))
            }
        })
        .child(top)
        .child(
            div()
                .mt(px(12.0))
                .text_size(px(18.0))
                .line_height(px(24.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(copy.title),
        )
        .child(div().text_style(TextStyle::Footnote).child(copy.line))
        .child(
            div()
                .mt(px(4.0))
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(copy.sets),
        )
}
