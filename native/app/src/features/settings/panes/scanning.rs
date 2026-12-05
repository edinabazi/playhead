//! Library › Scanning: which files are read, which folders are skipped, and covers beside the
//! files. Leaving the dialog with any of these changed reads every folder again.

use gpui_kit::{div, px, Context, IntoElement, ParentElement, PathPromptOptions, Styled};
use playhead_model::settings::{toggle_extension, FILE_FORMATS};

use super::toggle;
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{self, row, switch, text, Item, Section};
use crate::theme;
use crate::widgets::chip::Chip;
use crate::widgets::icon::Icon;
use crate::widgets::{Button, ButtonVariant};

pub fn section(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Section {
    let library = this.saved(cx).library.clone();
    rows::section(
        "Scanning",
        vec![
            formats(this, cx),
            ignored_folders(this, cx),
            switch(
                "folder-artwork",
                "Covers from the folder",
                "A cover.jpg or folder.jpg stands in for missing artwork",
                library.folder_artwork,
                toggle(cx, |s, on| s.library.folder_artwork = on),
            )
            .also("artwork album art image front"),
            switch(
                "rescan-on-launch",
                "Rescan on launch",
                "Read every folder again each time Playhead opens",
                library.rescan_on_launch,
                toggle(cx, |s, on| s.library.rescan_on_launch = on),
            ),
        ],
    )
}

/// A row with chips under its text.
pub(super) fn with_chips(
    title: &str,
    description: &str,
    chips: Vec<Chip>,
    control: Option<Button>,
) -> Item {
    let chips = (!chips.is_empty()).then(|| {
        div()
            .flex()
            .flex_wrap()
            .gap(px(theme::SPACE_2))
            .mt(px(theme::SPACE_4))
            .children(chips)
    });
    let element = row(
        text(title.to_string(), description.to_string()).children(chips),
        control.map(IntoElement::into_any_element),
    );
    Item::new(title, description, element)
}

/// The file formats as chips.
fn formats(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Item {
    let enabled = this.saved(cx).library.enabled_audio_extensions.clone();
    let chips = FILE_FORMATS
        .iter()
        .map(|&(extension, label)| {
            let on = enabled.iter().any(|value| value == extension);
            Chip::new(extension, label, on).on_click(cx.listener(move |this, _, _, cx| {
                this.set(cx, |s| toggle_extension(&mut s.library, extension))
            }))
        })
        .collect();
    let names: Vec<&str> = FILE_FORMATS.iter().map(|&(_, label)| label).collect();
    with_chips(
        "File formats",
        "Which audio files Playhead reads",
        chips,
        None,
    )
    .also(&names.join(" "))
}

/// Folder names never read, wherever they are: one picked adds its name, a chip clicked reads
/// that name again.
fn ignored_folders(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Item {
    let names = this.saved(cx).library.ignored_folders.clone();
    let chips = names
        .iter()
        .map(|name| {
            let remove = name.clone();
            Chip::new(format!("ignored-{name}"), name.clone(), true).on_click(cx.listener(
                move |this, _, _, cx| {
                    let remove = remove.clone();
                    this.set(cx, |s| s.library.ignored_folders.retain(|n| *n != remove))
                },
            ))
        })
        .collect();
    let description = if names.is_empty() {
        "Folders with a name you add here are never read, wherever they are"
    } else {
        "Never read, wherever they are. Click a name to read it again"
    };
    let entity = cx.entity();
    let add = Button::new("add-ignored-folder", "Add…")
        .variant(ButtonVariant::Secondary)
        .leading(Icon::FolderPlus)
        .on_click(move |_, _, cx| {
            let picked = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: true,
                prompt: None,
            });
            let entity = entity.clone();
            cx.spawn(async move |cx| {
                let Ok(Ok(Some(paths))) = picked.await else {
                    return;
                };
                let picked: Vec<String> = paths
                    .iter()
                    .filter_map(|path| path.file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .collect();
                entity.update(cx, |this, cx| {
                    this.set(cx, |s| {
                        for name in picked {
                            let known = &s.library.ignored_folders;
                            if !known.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                                s.library.ignored_folders.push(name);
                            }
                        }
                    })
                });
            })
            .detach();
        });
    with_chips("Folders to skip", description, chips, Some(add)).also("ignore exclude samples")
}
