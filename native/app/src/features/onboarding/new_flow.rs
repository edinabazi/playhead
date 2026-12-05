//! The new listener's first and third steps: hello, and where the music is. Folders start
//! reading the moment they're added, so nothing after this waits on the scan.

use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, IntoElement, ParentElement, SharedString, Styled,
    Window,
};

use super::motion::{rise, Clock};
use super::{layout, mark, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::{Button, ButtonVariant, Switch};
use crate::window::no_drag;

/// The hero mark's width for a window `width` wide.
pub fn hero_width(width: f32) -> f32 {
    ((width - layout::SIDE * 2.0) * 0.34).clamp(200.0, 380.0)
}

pub fn welcome(this: &Onboarding, window: &Window, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let width = f32::from(window.viewport_size().width);
    let words = div()
        .flex_1()
        .min_w_0()
        .child(rise(clock, 0.0, layout::wordmark(30.0)))
        .child(
            rise(clock, 0.1, layout::heading("Let's get your", 64.0, 68.0))
                .mt(px(44.0)),
        )
        .child(rise(clock, 0.17, layout::heading("music playing.", 64.0, 68.0)))
        .child(rise(
            clock,
            0.26,
            layout::subline(
                "Playhead plays the music you already have on your computer. No account, no \
                 streaming, no subscription. Four quick steps and you're listening.",
                500.0,
            ),
        ));
    layout::page()
        .child(layout::frame(
            div()
                .min_h_full()
                .flex()
                .items_center()
                .gap(px(56.0))
                .child(words)
                .child(mark::hero(clock, hero_width(width))),
        ))
        .child(layout::nav(
            clock,
            None,
            Some("Made by Edin, because every other player treats your own files as an afterthought.".into()),
            ("Get started", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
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

fn folder_row(clock: Clock, name: String, path: String, status: String, reading: bool) -> AnyElement {
    div()
        .h(px(64.0))
        .flex()
        .items_center()
        .gap(px(14.0))
        .child(if reading {
            mark::busy(clock, 20.0).into_any_element()
        } else {
            icon(Icon::Folder, 20.0, theme::muted()).into_any_element()
        })
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().text_style(TextStyle::Body).truncate().child(name))
                .child(
                    div()
                        .text_style(TextStyle::Caption)
                        .text_color(theme::muted())
                        .truncate()
                        .child(path),
                ),
        )
        .child(
            div()
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .whitespace_nowrap()
                .child(status),
        )
        .into_any_element()
}

pub fn folders(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let library = this.stores.library.read(cx);
    let reading = this.stores.scan.read(cx).running();
    let mut rows: Vec<AnyElement> = library
        .shell()
        .folders
        .iter()
        .map(|folder| {
            folder_row(
                clock,
                folder.name.clone(),
                folder.path.clone(),
                count(folder.track_ids.len(), "track", "tracks"),
                false,
            )
        })
        .collect();
    if reading {
        rows.push(folder_row(
            clock,
            "Reading…".into(),
            "Tracks show up here as each folder finishes".into(),
            String::new(),
            true,
        ));
    }
    let tracks: usize = library.shell().folders.iter().map(|f| f.track_ids.len()).sum();
    let watch = this.settings(cx).library.watch_folders;
    let empty = rows.is_empty();
    let count_rows = rows.len();
    let add_from_zone = this.hooks.add_folder.clone();
    let list = if empty {
        no_drag(div())
            .id("onboarding-drop")
            .mt(px(30.0))
            .h(px(200.0))
            .rounded(px(18.0))
            .border_1()
            .border_color(theme::line_strong())
            .bg(theme::ground())
            .hover(|zone| zone.bg(theme::wash_tint()))
            .cursor_pointer()
            .on_click(move |_, window, cx| add_from_zone(window, cx))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(18.0))
            .child(mark::still(96.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.0))
                    .child(div().text_style(TextStyle::BodyMedium).font_weight(gpui_kit::FontWeight::SEMIBOLD).child("Drop a music folder here"))
                    .child(
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme::muted())
                            .child("or click to pick one. Your Music folder is a good start."),
                    ),
            )
            .into_any_element()
    } else {
        div()
            .mt(px(30.0))
            .px(px(theme::SPACE_7))
            .rounded(px(16.0))
            .border_1()
            .border_color(theme::hairline())
            .bg(theme::ground())
            .children(rows.into_iter().enumerate().map(|(index, row)| {
                rise(
                    clock,
                    0.16 + index as f32 * 0.05,
                    div()
                        .when(index + 1 < count_rows, |row| row.border_b_1().border_color(theme::hairline()))
                        .child(row),
                )
            }))
            .into_any_element()
    };
    let add_folder = this.hooks.add_folder.clone();
    let controls = div()
        .mt(px(14.0))
        .flex()
        .items_center()
        .gap(px(14.0))
        .child(
            Button::new("onboarding-add-folder", "Add folder…")
                .variant(ButtonVariant::Secondary)
                .leading(Icon::FolderPlus)
                .on_click(move |_, window, cx| add_folder(window, cx)),
        )
        .child(
            div()
                .flex_1()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child("or drop folders anywhere on this window"),
        )
        .child(div().text_style(TextStyle::Footnote).child("Watch for new files"))
        .child(Switch::new("onboarding-watch").checked(watch).on_change(cx.listener(
            |this, on: &bool, _, cx| {
                let on = *on;
                this.set(cx, |settings| settings.library.watch_folders = on);
            },
        )));
    let note: Option<SharedString> = (tracks > 0 || reading).then(|| {
        let tracks = count(tracks, "track", "tracks");
        if reading {
            format!("{tracks} so far, still reading").into()
        } else {
            tracks.into()
        }
    });
    layout::page()
        .child(layout::screen(
            clock,
            "Where's your music?",
            "Add the folders you keep music in. Playhead starts reading them straight away, so \
             you can carry on while it works.",
            div().child(rise(clock, 0.14, list)).child(rise(clock, 0.22, controls)),
        ))
        .child(layout::nav(
            clock,
            Some(("Back", Box::new(cx.listener(|this, _, _, cx| this.back(cx))))),
            note,
            ("Continue", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}
