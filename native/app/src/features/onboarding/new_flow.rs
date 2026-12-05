//! The new listener's first and third steps: hello, and where the music is. Folders start
//! reading the moment they're added, so nothing after this waits on the scan.

use gpui_kit::{
    div, prelude::*, px, svg, AnyElement, Context, IntoElement, ParentElement,
    SharedString, Styled,
};

use super::{layout, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::{Button, ButtonVariant, Switch};

pub fn welcome(cx: &mut Context<Onboarding>) -> AnyElement {
    layout::page()
        .child(
            svg()
                .path("images/playhead-logo.svg")
                .absolute()
                .left(px(layout::SIDE))
                .top(px(64.0))
                .w(px(theme::LOGO_WIDTH))
                .h(px(theme::LOGO_HEIGHT))
                .text_color(theme::ink()),
        )
        .child(
            div()
                .absolute()
                .left(px(layout::SIDE))
                .top(px(168.0))
                .w(px(700.0))
                .child(layout::heading("Let's get your", 56.0, 58.0))
                .child(layout::heading("music playing.", 56.0, 58.0))
                .child(
                    div()
                        .mt(px(18.0))
                        .max_w(px(520.0))
                        .text_size(px(16.0))
                        .line_height(px(24.0))
                        .text_color(theme::muted())
                        .child(
                            "Playhead plays the music you already have on your computer. No \
                             account, no streaming, no subscription. Four quick steps and you're \
                             listening.",
                        ),
                ),
        )
        .child(layout::nav(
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

fn folder_row(name: String, path: String, status: String, reading: bool) -> AnyElement {
    div()
        .h(px(60.0))
        .flex()
        .items_center()
        .gap(px(14.0))
        .child(icon(if reading { Icon::Loader } else { Icon::Folder }, 20.0, theme::muted()))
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
    let library = this.stores.library.read(cx);
    let reading = this.stores.scan.read(cx).running();
    let mut rows: Vec<AnyElement> = library
        .shell()
        .folders
        .iter()
        .map(|folder| {
            folder_row(
                folder.name.clone(),
                folder.path.clone(),
                count(folder.track_ids.len(), "track", "tracks"),
                false,
            )
        })
        .collect();
    if reading {
        rows.push(folder_row(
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
    let list = div()
        .mt(px(26.0))
        .px(px(theme::SPACE_7))
        .rounded(px(12.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::ground())
        .when(empty, |list| {
            list.child(
                div()
                    .h(px(60.0))
                    .flex()
                    .items_center()
                    .text_style(TextStyle::Footnote)
                    .text_color(theme::muted())
                    .child("No folders yet. Your Music folder is a good start."),
            )
        })
        .children(rows.into_iter().enumerate().map(|(index, row)| {
            div()
                .when(index + 1 < count_rows, |row| row.border_b_1().border_color(theme::hairline()))
                .child(row)
        }));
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
            "Where's your music?",
            "Add the folders you keep music in. Playhead starts reading them straight away, so \
             you can carry on while it works.",
            div().child(list).child(controls),
        ))
        .child(layout::nav(
            Some(("Back", Box::new(cx.listener(|this, _, _, cx| this.back(cx))))),
            note,
            ("Continue", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}
