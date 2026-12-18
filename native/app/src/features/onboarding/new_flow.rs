//! The new listener's first and third steps: hello, and where the music is: one big place to
//! drop a folder or pick one, the folders added so far, and whether to watch them. Folders
//! start reading the moment they're added, so nothing after this waits on the scan.

use gpui_kit::{div, prelude::*, px, AnyElement, Context, ExternalPaths, IntoElement, ParentElement, SharedString, Styled, Window};

use super::motion::{rise, Clock};
use super::{layout, mark, AddFolder, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::button::{Button, ButtonSize, ButtonVariant};
use crate::widgets::icon::{icon, Icon};
use crate::window::no_drag;
use crate::widgets::Switch;

/// Three reasons to stay, side by side under the headline.
const POINTS: [(Icon, &str, &str); 3] = [
    (Icon::Volume2, "Bit-perfect sound", "Nothing added, nothing lost"),
    (Icon::AudioWaveform, "Waveforms you can scrub", "With cues and loops"),
    (Icon::Heart, "Yours to keep", "No subscription, no account"),
];

fn point(clock: Clock, index: usize, (glyph, title, line): (Icon, &'static str, &'static str)) -> impl IntoElement {
    rise(
        clock,
        0.24 + index as f32 * 0.06,
        div()
            .w(px(POINT_W))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .child(icon(glyph, 22.0, theme::ink()))
            .child(div().mt(px(theme::SPACE_5)).text_style(TextStyle::BodyMedium).child(title))
            .child(div().mt(px(theme::SPACE_1)).text_style(TextStyle::Footnote).text_color(theme::muted()).child(line)),
    )
}

const POINT_W: f32 = 200.0;

pub fn welcome(this: &Onboarding, _: &Window, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    layout::page()
        .child(layout::frame(
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(layout::hero(clock, "Playhead", "The music you own deserves a better player", None))
                .child(
                    div()
                        .mt(px(theme::SPACE_9 + theme::SPACE_9))
                        .flex()
                        .gap(px(theme::SPACE_8))
                        .children(POINTS.into_iter().enumerate().map(|(index, p)| point(clock, index, p))),
                )
                .child(rise(
                    clock,
                    0.45,
                    div().mt(px(theme::SPACE_9 + theme::SPACE_9)).child(
                        Button::new("onboarding-start", "Get started")
                            .size(ButtonSize::Large)
                            .on_click(cx.listener(|this, _, _, cx| this.next(cx))),
                    ),
                )),
        ))
        .into_any_element()
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// The big place to drop a folder, or click to pick one. While a folder is read it says so,
/// with the count climbing.
fn drop_area(clock: Clock, reading: bool, tracks: usize, add: AddFolder, has_folders: bool) -> impl IntoElement {
    let pick = add.clone();
    let inside = if reading {
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(mark::busy(clock, 28.0))
            .child(div().mt(px(theme::SPACE_6)).text_style(TextStyle::BodyMedium).child("Reading your music"))
            .child(
                div()
                    .mt(px(theme::SPACE_1))
                    .text_style(TextStyle::Footnote)
                    .text_color(theme::muted())
                    .child(SharedString::from(format!("{} so far", count(tracks, "track", "tracks")))),
            )
    } else {
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(icon(Icon::FolderPlus, 28.0, theme::muted()))
            .child(
                div().mt(px(theme::SPACE_6)).text_style(TextStyle::BodyMedium).child(if has_folders {
                    "Drop another folder here"
                } else {
                    "Drop your music folder here"
                }),
            )
            .child(
                div()
                    .mt(px(theme::SPACE_1))
                    .text_style(TextStyle::Footnote)
                    .text_color(theme::muted())
                    .child("Add as many as you like"),
            )
            .child(
                div().mt(px(theme::SPACE_7)).child(
                    Button::new("onboarding-choose-folder", "Choose a folder")
                        .variant(ButtonVariant::Secondary)
                        .on_click(move |_, window, cx| pick(window, cx)),
                ),
            )
    };
    no_drag(div())
        .id("onboarding-drop")
        .w_full()
        .h(px(if has_folders { 200.0 } else { 260.0 }))
        .rounded(px(theme::RADIUS_MD + 4.0))
        .border_1()
        .border_color(theme::hairline())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|area| area.bg(theme::hover_tint()))
        .drag_over::<ExternalPaths>(|area, _, _, _| area.bg(theme::wash_tint()).border_color(theme::line_strong()))
        .on_click(move |_, window, cx| add(window, cx))
        .child(inside)
}

/// `path` with the home folder written as `~`, the way Finder people read it.
fn from_home(path: &str) -> SharedString {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && path.starts_with(&home) => format!("~{}", &path[home.len()..]).into(),
        _ => path.to_string().into(),
    }
}

/// A folder that's been added: its name, where it is, and how many tracks it has.
fn folder_line(name: SharedString, path: SharedString, tracks: usize) -> impl IntoElement {
    div()
        .h(px(theme::ROW_SIDEBAR + theme::SPACE_3))
        .flex()
        .items_center()
        .gap(px(theme::SPACE_5))
        .child(icon(Icon::Folder, 16.0, theme::muted()))
        .child(div().flex_none().text_style(TextStyle::Body).child(name))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .child(path),
        )
        .child(
            div()
                .flex_none()
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .child(SharedString::from(count(tracks, "track", "tracks"))),
        )
}

pub fn folders(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let library = this.stores.library.read(cx);
    let reading = this.stores.scan.read(cx).running();
    let folders: Vec<(SharedString, SharedString, usize)> = library
        .shell()
        .folders
        .iter()
        .map(|folder| (folder.name.clone().into(), from_home(&folder.path), folder.track_ids.len()))
        .collect();
    let tracks: usize = folders.iter().map(|(_, _, n)| n).sum();
    let has_folders = !folders.is_empty();
    let watch = this.settings(cx).library.watch_folders;
    let body = div()
        .w_full()
        .child(rise(clock, 0.12, drop_area(clock, reading, tracks, this.hooks.add_folder.clone(), has_folders)).w_full())
        .when(has_folders, |body| {
            body.child(
                rise(
                    clock,
                    0.18,
                    div()
                        .mt(px(theme::SPACE_8))
                        .child(layout::label(if reading { "Reading" } else { "Added" }))
                        .children(folders.into_iter().map(|(name, path, n)| folder_line(name, path, n))),
                ),
            )
        })
        .child(rise(
            clock,
            0.24,
            div().mt(px(theme::SPACE_8)).child(layout::row(
                "Keep up with new files",
                "Music you add to these folders shows up on its own",
                Switch::new("onboarding-watch").checked(watch).on_change(cx.listener(|this, on: &bool, _, cx| {
                    let on = *on;
                    this.set(cx, |settings| settings.library.watch_folders = on);
                })),
            )),
        ));
    layout::page()
        .child(layout::screen(
            clock,
            "Add your music",
            "Choose the folders it lives in. Playhead reads them in the background while you finish setting up.",
            layout::COLUMN,
            body,
        ))
        .into_any_element()
}
