//! The upgrade flow's own steps after the welcome: what's new for how they listen, and ready.

use gpui_kit::{div, prelude::*, px, AnyElement, App, Context, Entity, IntoElement, ParentElement, SharedString, Styled, Window};
use playhead_model::onboarding::Listener;

use super::facts;
use super::motion::{rise, Clock};
use super::rows::{row, tile, Row};
use super::upgrade_welcome::number;
use super::{layout, nav, themes, tune, Onboarding};
use crate::stores::LibraryStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};

/// The listen step's line when there's no guess to explain.
pub const ANY: &str = "Pick any. It only sets defaults";

/// Why the cards were picked, in the person's own numbers.
pub fn guess_line(guessed: &[Listener], library: &Entity<LibraryStore>, cx: &App) -> String {
    let came = facts::came_with(library, cx);
    match guessed.first() {
        Some(Listener::Dj) => format!("Guessed from your {} hot cues", number(came.hot_cues)),
        Some(Listener::Audiophile) => "Guessed from your lossless files".into(),
        Some(Listener::Collector) => format!("Guessed from your {} folders", number(came.folders)),
        Some(Listener::Casual) | None => ANY.into(),
    }
}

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
    if this.picked.contains(&Listener::Dj) {
        columns.push(sets(clock, delay(columns.len())).into_any_element());
    }
    if this.picked.contains(&Listener::Audiophile) {
        columns.push(ears(clock, delay(columns.len())).into_any_element());
    }
    columns.push(library(clock, delay(columns.len())).into_any_element());
    columns.push(everywhere(clock, delay(columns.len())).into_any_element());
    columns.truncate(3);
    let moved = div()
        .mt(px(theme::SPACE_9 + theme::SPACE_4))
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
            layout::header(clock, Icon::Star, "What's new in 1.0", Some("Picked for how you listen".into())),
            layout::WIDE,
            div()
                .child(
                    // However many columns this listener gets, they sit in the middle.
                    div().flex().justify_center().gap(px(theme::SPACE_9 + theme::SPACE_6)).children(columns),
                )
                .child(rise(clock, 0.5, moved)),
        ))
        .child(nav::bar(this, cx))
        .into_any_element()
}

pub fn ready(this: &Onboarding, _: &Window, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let integrations = this.stores.integrations.read(cx);
    let accounts: Vec<(&'static str, String)> = [
        ("Last.fm", integrations.lastfm().connected, integrations.lastfm().username.clone()),
        ("SoundCloud", integrations.soundcloud().connected, integrations.soundcloud().username.clone()),
    ]
    .into_iter()
    .filter(|(_, connected, _)| *connected)
    .map(|(name, _, user)| {
        let line = match user {
            Some(user) => format!("Signed in as {user}"),
            None => "Signed in".to_string(),
        };
        (name, line)
    })
    .collect();
    let has_accounts = !accounts.is_empty();
    let selected = tune::theme_index(this.settings(cx).appearance.theme);
    let entity = cx.entity().downgrade();
    let themes = themes::section(clock, if has_accounts { 0.22 } else { 0.12 }, selected, move |index, _, cx| {
        let _ = entity.update(cx, |this, cx| tune::set_theme(this, index, cx));
    });
    let body = div()
        .flex()
        .flex_col()
        .items_center()
        .when(has_accounts, |body| {
            body.child(layout::label_centred("Accounts")).children(accounts.into_iter().enumerate().map(|(index, (name, line))| {
                rise(
                    clock,
                    0.12 + index as f32 * 0.05,
                    row(Row {
                        id: SharedString::from(format!("account-{index}")),
                        art: tile(Icon::RadioTower, true),
                        title: name.into(),
                        line: Some(line.into()),
                        end: None,
                    }),
                )
            }))
        })
        .child(themes.when(has_accounts, |themes| themes.mt(px(theme::SPACE_9))));
    layout::page()
        .child(layout::screen(
            clock,
            layout::header(clock, Icon::CircleCheck, "You're all set", Some("Everything came across as it was".into())),
            layout::COLUMN,
            body,
        ))
        .child(nav::bar(this, cx))
        .into_any_element()
}
