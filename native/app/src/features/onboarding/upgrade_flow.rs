//! The upgrade's second step: what's new in 1.0, starting with what fits the library they
//! brought. The guess only orders the groups; an upgrade keeps every setting it came with.

use gpui_kit::{div, px, AnyElement, Context, IntoElement, ParentElement, Styled};
use playhead_model::onboarding::Listener;

use super::motion::{rise, Clock};
use super::{layout, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};

/// A group of what's new: its label, then one line per feature with its icon.
fn column(clock: Clock, delay: f32, heading: &'static str, items: [(Icon, &'static str); 3]) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .child(rise(clock, delay, layout::label(heading)))
        .children(items.into_iter().enumerate().map(move |(index, (glyph, title))| {
            rise(
                clock,
                delay + 0.06 + index as f32 * 0.05,
                div()
                    .h(px(theme::ROW_SIDEBAR + theme::SPACE_3))
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_5))
                    .child(icon(glyph, 16.0, theme::muted()))
                    .child(div().text_style(TextStyle::Body).child(title)),
            )
        }))
}

fn sets(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "For your sets", [
        (Icon::Keyboard, "Hot cues on the number keys"),
        (Icon::Repeat, "Bar loops and jumps"),
        (Icon::Upload, "Export to rekordbox and Traktor"),
    ])
}

fn ears(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "For your ears", [
        (Icon::Activity, "The full signal path, bit-perfect"),
        (Icon::Disc, "Gapless and native DSD"),
        (Icon::SlidersVertical, "An EQ for each output"),
    ])
}

fn library(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "Your library", [
        (Icon::AudioWaveform, "Finds fake lossless files"),
        (Icon::Copy, "Compare and clear duplicates"),
        (Icon::Link, "Relink missing files"),
    ])
}

fn everywhere(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "Everywhere", [
        (Icon::Search, "Settings you can search"),
        (Icon::ListStart, "A mini player that stays on top"),
        (Icon::Sun, "A light theme"),
    ])
}

pub fn whats_new(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let delay = |index: usize| 0.12 + index as f32 * 0.08;
    let mut columns: Vec<AnyElement> = Vec::new();
    if this.guessed.contains(&Listener::Dj) {
        columns.push(sets(clock, delay(columns.len())).into_any_element());
    }
    if this.guessed.contains(&Listener::Audiophile) {
        columns.push(ears(clock, delay(columns.len())).into_any_element());
    }
    columns.push(library(clock, delay(columns.len())).into_any_element());
    columns.push(everywhere(clock, delay(columns.len())).into_any_element());
    if columns.len() < 3 {
        columns.insert(0, ears(clock, delay(0)).into_any_element());
    }
    columns.truncate(3);
    let moved = div()
        .mt(px(theme::SPACE_9 + theme::SPACE_6))
        .flex()
        .justify_center()
        .items_center()
        .gap(px(theme::SPACE_3))
        .text_style(TextStyle::Footnote)
        .text_color(theme::muted())
        .child(icon(Icon::ArrowRight, 14.0, theme::muted()))
        .child("Moved: the EQ is in the player's Sound card, Library health is in Settings");
    layout::page()
        .child(layout::screen(
            clock,
            "What's new in 1.0",
            "Your music, playlists and settings came across untouched.",
            layout::WIDE,
            div()
                .child(div().flex().justify_center().gap(px(theme::SPACE_9 + theme::SPACE_6)).children(columns))
                .child(rise(clock, 0.5, moved)),
        ))
        .into_any_element()
}
