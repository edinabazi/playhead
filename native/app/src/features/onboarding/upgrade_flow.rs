//! The upgrade flow's own steps: what 1.0 is and what came across, what's new for how they
//! listen, and ready. The stats were measured against 0.4 on macOS, on the same library.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, Context, Entity, FontWeight, IntoElement,
    ParentElement, SharedString, Styled, Window,
};
use playhead_model::onboarding::Listener;

use super::facts;
use super::motion::{rise, Clock};
use super::upgrade_welcome::number;
use super::{layout, mark, new_flow, themes, tune, Onboarding};
use crate::stores::LibraryStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, icon_stroke, Icon};

/// Why the cards were picked, in the person's own numbers.
pub fn guess_line(guessed: &[Listener], library: &Entity<LibraryStore>, cx: &App) -> String {
    let came = facts::came_with(library, cx);
    let reason = match guessed.first() {
        Some(Listener::Dj) => format!("You've set {} hot cues, so DJ seemed likely.", number(came.hot_cues)),
        Some(Listener::Audiophile) => "Most of your files are lossless, so I'd guess sound matters to you.".into(),
        Some(Listener::Collector) => format!("{} folders is a proper collection.", number(came.folders)),
        Some(Listener::Casual) => "Nothing jumped out, so I went with just listening.".into(),
        None => return "Pick whatever fits, even all four. It only sets defaults.".into(),
    };
    format!("I took a guess from your library. {reason} Change it if I'm wrong.")
}

struct Item(&'static str, &'static str);

fn column(clock: Clock, delay: f32, heading: &'static str, items: [Item; 3]) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(20.0))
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
        .children(items.into_iter().enumerate().map(move |(index, Item(title, line))| {
            rise(
                clock,
                delay + 0.06 + index as f32 * 0.05,
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(div().text_size(px(17.0)).line_height(px(23.0)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_style(TextStyle::Footnote).text_color(theme::muted()).child(line)),
            )
        }))
}

fn sets(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "For your sets", [
        Item("Hot cues 1 to 8", "Set them with the number keys, clear them with Option."),
        Item("Bar loops and jumps", "O loops, [ and ] jump. Pick the sizes in Settings › DJ."),
        Item("rekordbox and Traktor", "Export any playlist straight into your DJ software."),
    ])
}

fn ears(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "For your ears", [
        Item("Signal path", "Every stage between the file and your DAC, and when it stays bit-perfect."),
        Item("Gapless and DSD", "Albums play without gaps. DSD plays natively or over DoP."),
        Item("An EQ for each output", "Your headphones and your speakers each get their own curve."),
    ])
}

fn library(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "Your library", [
        Item("Lossless check", "Finds the FLACs that started life as MP3s. Right-click a track for its spectrogram."),
        Item("Duplicates", "Compare the copies side by side and keep the best one."),
        Item("Missing files", "Relink moved tracks without losing cues or playlists."),
    ])
}

fn everywhere(clock: Clock, delay: f32) -> impl IntoElement {
    column(clock, delay, "Everywhere", [
        Item("Settings you can search", "Every option in one window. Type to find it."),
        Item("Mini player on top", "Keep it above everything else while you work."),
        Item("A light theme", "Or let it follow your system."),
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
                    "Moved: the EQ lives in the Sound card now (the sliders button in the player), \
                     and Library health is in Settings.",
                ),
        );
    layout::page()
        .child(layout::screen(
            clock,
            "What's new for you",
            "There's a lot more in 1.0 than fits here. These are the bits that matter for how you listen.",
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

pub fn ready(this: &Onboarding, window: &Window, cx: &mut Context<Onboarding>) -> AnyElement {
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
    let line = if accounts.is_empty() {
        "Everything carried over. One last thing, then you're back to your music."
    } else {
        "Everything carried over, sign-ins included. One last thing, then you're back to your music."
    };
    let has_accounts = !accounts.is_empty();
    let theme = tune::theme_index(this.settings(cx).appearance.theme);
    let entity = cx.entity().downgrade();
    let themes = themes::section(
        clock,
        if has_accounts { 0.22 } else { 0.14 },
        "New in 1.0: there's a light one now",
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
        .child(themes.mt(px(30.0)))
        .child(rise(
            clock,
            0.5,
            div()
                .mt(px(22.0))
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(SharedString::from("All of this is in Settings later too.")),
        ));
    let width = f32::from(window.viewport_size().width);
    let row = div()
        .flex()
        .items_center()
        .gap(px(56.0))
        .child(body.flex_1().min_w_0())
        .when(width > 940.0, |row| {
            row.child(div().mt(px(30.0)).child(mark::hero(clock, new_flow::hero_width(width) * 0.72)))
        });
    layout::page()
        .child(layout::screen(clock, "You're all set", line, row))
        .child(layout::nav(
            clock,
            Some(("Back", Box::new(cx.listener(|this, _, _, cx| this.back(cx))))),
            None,
            ("Start listening", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}
