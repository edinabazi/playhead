//! The upgrade flow's own steps: what 1.0 is and what came across, what's new for how they
//! listen, and ready. The stats were measured against 0.4 on macOS, on the same library.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, Context, Entity, FontWeight, IntoElement,
    ParentElement, SharedString, Styled,
};
use playhead_model::onboarding::Listener;

use super::facts::{self, CameWith};
use super::{layout, tune, Onboarding};
use crate::stores::LibraryStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};

const STATS: [(&str, &str); 4] = [
    ("17 MB", "to download, down from 152 MB"),
    ("290 MB", "of memory, down from about 500"),
    ("1 process", "where 0.4 ran four"),
    ("0.3 s", "to sort 100,000 tracks"),
];

fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn figure(value: String, label: String, size: f32, line: f32) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SPACE_1))
        .child(
            div()
                .text_size(px(size))
                .line_height(px(line))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .child(value),
        )
        .child(
            div()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(label),
        )
}

fn came_row(came: &CameWith) -> impl IntoElement {
    let plural = |n: usize, one: &str, many: &str| if n == 1 { one.to_string() } else { many.to_string() };
    // Tracks always show; the rest only when there's something to count.
    let items: Vec<(String, String)> = [
        (came.tracks, format!("tracks in {} {}", came.folders, plural(came.folders, "folder", "folders"))),
        (came.playlists, plural(came.playlists, "playlist", "playlists")),
        (came.hot_cues, plural(came.hot_cues, "hot cue", "hot cues")),
        (came.favourites, plural(came.favourites, "favourite", "favourites")),
    ]
    .into_iter()
    .enumerate()
    .filter(|(index, (count, _))| *index == 0 || *count > 0)
    .map(|(_, (count, label))| (number(count), label))
    .collect();
    div()
        .mt(px(32.0))
        .px(px(theme::SPACE_7))
        .py(px(theme::SPACE_6))
        .rounded(px(12.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::ground())
        .flex()
        .items_center()
        .gap(px(theme::SPACE_9))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(theme::SPACE_3))
                .child(icon(Icon::Check, 16.0, theme::ink()))
                .child("Came with you"),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .justify_between()
                .gap(px(theme::SPACE_7))
                .children(items.into_iter().map(|(value, label)| figure(value, label, 17.0, 22.0))),
        )
}

pub fn welcome(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let came = facts::came_with(&this.stores.library, cx);
    let stats = div()
        .mt(px(30.0))
        .grid()
        .grid_cols(4)
        .gap(px(24.0))
        .children(STATS.map(|(value, label)| {
            div()
                .pt(px(14.0))
                .border_t_1()
                .border_color(theme::hairline())
                .child(figure(value.into(), label.into(), 30.0, 34.0))
        }));
    layout::page()
        .child(layout::screen(
            "This is Playhead 1.0",
            "I rebuilt the whole thing from scratch as a real native app, not a web page in a \
             wrapper. Your library came across exactly as it was, so there's nothing to redo.",
            div().child(stats).child(came_row(&came)),
        ))
        .child(layout::nav(
            Some(("Skip all this", Box::new(cx.listener(|this, _, _, cx| this.finish(cx))))),
            None,
            ("Next", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}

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

fn column(heading: &'static str, items: [Item; 3]) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SPACE_6))
        .pt(px(14.0))
        .border_t_1()
        .border_color(theme::hairline())
        .child(div().text_style(TextStyle::Caption).text_color(theme::muted()).child(heading))
        .children(items.map(|Item(title, line)| {
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(div().text_style(TextStyle::BodyMedium).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_style(TextStyle::Footnote).text_color(theme::muted()).child(line))
        }))
}

fn sets() -> impl IntoElement {
    column("For your sets", [
        Item("Hot cues 1 to 8", "Set them with the number keys, clear them with Option."),
        Item("Bar loops and jumps", "O loops, [ and ] jump. Pick the sizes in Settings › DJ."),
        Item("rekordbox and Traktor", "Export any playlist straight into your DJ software."),
    ])
}

fn ears() -> impl IntoElement {
    column("For your ears", [
        Item("Signal path", "Every stage between the file and your DAC, and when it stays bit-perfect."),
        Item("Gapless and DSD", "Albums play without gaps. DSD plays natively or over DoP."),
        Item("An EQ for each output", "Your headphones and your speakers each get their own curve."),
    ])
}

fn library() -> impl IntoElement {
    column("Your library", [
        Item("Lossless check", "Finds the FLACs that started life as MP3s. Right-click a track for its spectrogram."),
        Item("Duplicates", "Compare the copies side by side and keep the best one."),
        Item("Missing files", "Relink moved tracks without losing cues or playlists."),
    ])
}

fn everywhere() -> impl IntoElement {
    column("Everywhere", [
        Item("Settings you can search", "Every option in one window. Type to find it."),
        Item("Mini player on top", "Keep it above everything else while you work."),
        Item("A light theme", "Or let it follow your system."),
    ])
}

pub fn whats_new(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let mut columns: Vec<AnyElement> = Vec::new();
    if this.picked.contains(&Listener::Dj) {
        columns.push(sets().into_any_element());
    }
    if this.picked.contains(&Listener::Audiophile) {
        columns.push(ears().into_any_element());
    }
    columns.push(library().into_any_element());
    columns.push(everywhere().into_any_element());
    columns.truncate(3);
    let moved = div()
        .mt(px(22.0))
        .text_style(TextStyle::Footnote)
        .text_color(theme::muted())
        .child(
            "Moved: the EQ lives in the Sound card now (the sliders button in the player), and \
             Library health is in Settings.",
        );
    layout::page()
        .child(layout::screen(
            "What's new for you",
            "There's a lot more in 1.0 than fits here. These are the bits that matter for how you listen.",
            div()
                .child(div().mt(px(26.0)).grid().grid_cols(3).gap(px(32.0)).children(columns))
                .child(moved),
        ))
        .child(layout::nav(
            Some(("Back", Box::new(cx.listener(|this, _, _, cx| this.back(cx))))),
            None,
            ("Next", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}

pub fn ready(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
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
    let theme = tune::theme_index(this.settings(cx).appearance.theme);
    let entity = cx.entity().downgrade();
    let body = div()
        .mt(px(26.0))
        .max_w(px(560.0))
        .when(!accounts.is_empty(), |body| {
            body.child(layout::panel(
                "Accounts",
                accounts
                    .into_iter()
                    .map(|(name, line)| layout::row(&name, &line, icon(Icon::Check, 18.0, theme::ink())))
                    .collect(),
            ))
        })
        .child(layout::theme_bar("New in 1.0: there's a light one now", theme, move |index, _, cx| {
            let _ = entity.update(cx, |this, cx| tune::set_theme(this, index, cx));
        }))
        .child(
            div()
                .mt(px(18.0))
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(SharedString::from("All of this is in Settings later too.")),
        );
    layout::page()
        .child(layout::screen("You're all set", line, body))
        .child(layout::nav(
            Some(("Back", Box::new(cx.listener(|this, _, _, cx| this.back(cx))))),
            None,
            ("Start listening", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}
