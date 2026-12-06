//! The new listener's first and third steps: hello, and where the music is. Folders start
//! reading the moment they're added, so nothing after this waits on the scan.

use gpui_kit::{div, prelude::*, px, AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Window};

use super::motion::rise;
use super::rows::{row, tile, tile_with, Number, Row};
use super::{layout, mark, nav, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::Icon;
use crate::widgets::Switch;

pub fn welcome(this: &Onboarding, _: &Window, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    layout::page()
        .child(layout::frame(
            div().min_h_full().flex().items_center().child(layout::hero(
                clock,
                "Playhead",
                "The music you own deserves a better player",
                "Bit-perfect sound · Waveforms you can scrub · No subscription".into(),
            )),
        ))
        .child(nav::bar(this, cx))
        .into_any_element()
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

fn meta(text: String) -> AnyElement {
    div().text_style(TextStyle::Caption).text_color(theme::muted()).child(SharedString::from(text)).into_any_element()
}

pub fn folders(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let library = this.stores.library.read(cx);
    // The other rows keep the number column only when there are numbered folders to line up with.
    let numbered = !library.shell().folders.is_empty();
    let blank = || if numbered { Number::Blank } else { Number::Gone };
    let reading = this.stores.scan.read(cx).running();
    let mut rows: Vec<AnyElement> = library
        .shell()
        .folders
        .iter()
        .enumerate()
        .map(|(index, folder)| {
            row(Row {
                id: SharedString::from(format!("folder-{index}")),
                number: Number::Shown(index + 1),
                art: tile(Icon::Folder, true),
                title: folder.name.clone().into(),
                line: Some(folder.path.clone().into()),
                end: Some(meta(count(folder.track_ids.len(), "track", "tracks"))),
            })
            .into_any_element()
        })
        .collect();
    let tracks: usize = library.shell().folders.iter().map(|f| f.track_ids.len()).sum();
    if reading {
        rows.push(
            row(Row {
                id: "folder-reading".into(),
                number: blank(),
                art: tile_with(mark::busy(clock, 18.0)),
                title: "Reading…".into(),
                line: None,
                end: None,
            })
            .into_any_element(),
        );
    }
    let add = this.hooks.add_folder.clone();
    rows.push(
        row(Row {
            id: "folder-add".into(),
            number: blank(),
            art: tile(Icon::Plus, true),
            title: "Add a folder".into(),
            line: Some("Or drop one anywhere on the window".into()),
            end: None,
        })
        .cursor_pointer()
        .on_click(move |_, window, cx| add(window, cx))
        .into_any_element(),
    );
    let watch = this.settings(cx).library.watch_folders;
    rows.push(
        row(Row {
            id: "folder-watch".into(),
            number: blank(),
            art: tile(Icon::RefreshCw, false),
            title: "Watch for new files".into(),
            line: Some("New music shows up by itself".into()),
            end: Some(
                Switch::new("onboarding-watch")
                    .checked(watch)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        let on = *on;
                        this.set(cx, |settings| settings.library.watch_folders = on);
                    }))
                    .into_any_element(),
            ),
        })
        .into_any_element(),
    );
    let line = if tracks == 0 && !reading {
        "Add the folders you keep music in".to_string()
    } else if reading {
        format!("{} so far, still reading", count(tracks, "track", "tracks"))
    } else {
        count(tracks, "track", "tracks")
    };
    layout::page()
        .child(layout::screen(
            clock,
            layout::header(clock, Icon::FolderOpen, "Where's your music?", Some(line.into())),
            div().max_w(px(layout::COLUMN)).children(
                rows.into_iter().enumerate().map(|(index, row)| rise(clock, 0.12 + index as f32 * 0.05, row)),
            ),
        ))
        .child(nav::bar(this, cx))
        .into_any_element()
}
