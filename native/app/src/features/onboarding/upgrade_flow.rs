//! The upgrade flow's own steps: what 1.0 is and what came across, what's new for how they
//! listen, and ready. The stats were measured against 0.4 on macOS, on the same library.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, Context, Entity, FontWeight, IntoElement,
    ParentElement, Styled, Window,
};
use playhead_model::onboarding::Listener;

use super::facts;
use super::motion::{rise, Clock};
use super::upgrade_welcome::number;
use super::{layout, themes, tune, Onboarding};
use crate::stores::LibraryStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, icon_stroke, Icon};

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

struct Item(&'static str);

fn column(clock: Clock, delay: f32, heading: &'static str, items: [Item; 3]) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .pt(px(16.0))
        .border_t_1()
        .border_color(theme::hairline())
        .child(rise(
            clock,
            delay,
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().size(px(6.0)).rounded_full().bg(theme::brand()))
                .child(div().text_style(TextStyle::Footnote).font_weight(FontWeight::SEMIBOLD).child(heading)),
        ))
        .children(items.into_iter().enumerate().map(move |(index, Item(title))| {
            rise(clock, delay + 0.06 + index as f32 * 0.05, div().text_style(TextStyle::Body).child(title))
        }))
}

fn sets(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "For your sets", [
        Item("Hot cues on the number keys"),
        Item("Bar loops and jumps"),
        Item("Export to rekordbox and Traktor"),
    ])
}

fn ears(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "For your ears", [
        Item("The full signal path, bit-perfect"),
        Item("Gapless and native DSD"),
        Item("An EQ for each output"),
    ])
}

fn library(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "Your library", [
        Item("Finds fake lossless files"),
        Item("Compare and clear duplicates"),
        Item("Relink missing files"),
    ])
}

fn everywhere(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "Everywhere", [
        Item("Settings you can search"),
        Item("A mini player that stays on top"),
        Item("A light theme"),
    ])
}

pub fn whats_new(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let delay = |index: usize| 0.14 + index as f32 * 0.1;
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
        .mt(px(32.0))
        .px(px(18.0))
        .py(px(14.0))
        .rounded(px(12.0))
        .bg(theme::wash_tint())
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(icon(Icon::ArrowRight, 15.0, theme::muted()))
        .child(
            div()
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .child(
                    "Moved: the EQ is in the player's Sound card, Library health is in Settings",
                ),
        );
    layout::page()
        .child(layout::screen(
            clock,
            "What's new",
            None,
            div()
                .child(div().mt(px(32.0)).grid().grid_cols(3).gap(px(36.0)).children(columns))
                .child(rise(clock, 0.6, moved)),
        ))
        .child(layout::nav(
            clock,
            Some(("Back", Box::new(cx.listener(|this, _, _, cx| this.back(cx))))),
            None,
            ("Next", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}

pub fn ready(this: &Onboarding, _: &Window, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let integrations = this.stores.integrations.read(cx);
    let accounts: Vec<(String, String)> = [
        ("Last.fm", integrations.lastfm().connected, integrations.lastfm().username.clone()),
        ("SoundCloud", integrations.soundcloud().connected, integrations.soundcloud().username.clone()),
    ]
    .into_iter()
    .filter(|(_, connected, _)| *connected)
    .map(|(name, _, user)| {
        let line = match user {
            Some(user) => format!("Still signed in as {user}"),
            None => "Still signed in".to_string(),
        };
        (name.to_string(), line)
    })
    .collect();
    let has_accounts = !accounts.is_empty();
    let theme = tune::theme_index(this.settings(cx).appearance.theme);
    let entity = cx.entity().downgrade();
    let themes = themes::section(
        clock,
        if has_accounts { 0.22 } else { 0.14 },
        None,
        theme,
        move |index, _, cx| {
            let _ = entity.update(cx, |this, cx| tune::set_theme(this, index, cx));
        },
    );
    let body = div()
        .mt(px(30.0))
        .max_w(px(620.0))
        .when(has_accounts, |body| {
            body.child(rise(
                clock,
                0.14,
                layout::panel(
                    "Accounts",
                    accounts
                        .into_iter()
                        .map(|(name, line)| {
                            layout::row(&name, &line, icon_stroke(Icon::Check, 18.0, theme::brand(), 2.4))
                        })
                        .collect(),
                ),
            ))
        })
        .child(themes.mt(px(30.0)));
    layout::page()
        .child(layout::screen(clock, "You're all set", None, body))
        .child(layout::nav(
            clock,
            Some(("Back", Box::new(cx.listener(|this, _, _, cx| this.back(cx))))),
            None,
            ("Start listening", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}
