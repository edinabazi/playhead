//! The Library pane (`LibrarySettingsPane.tsx`): display mode, subfolders, watched folders,
//! audio analysis, duplicates and file formats.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, Context, FontWeight, IntoElement, ParentElement,
    SharedString, Styled, Window,
};
use playhead_model::actions::Tone;
use playhead_model::settings::{footer_status, LibraryMode, FILE_FORMATS};

use super::controls::{action_card, card, footer, pane_body, switch_card, title_block};
use super::dialog::SettingsDialog;
use crate::theme;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::IconButton;

fn display_mode(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let options = [
        (
            LibraryMode::Library,
            "Library",
            Icon::ListMusic,
            "Combines folders into one library.",
        ),
        (
            LibraryMode::Folder,
            "Folder",
            Icon::FolderOpen,
            "Keeps your folders visible.",
        ),
    ];
    let current = this.draft.library.mode;
    let buttons = options.map(|(mode, label, glyph, description)| {
        let active = mode == current;
        let color = if active {
            theme::primary_foreground()
        } else {
            theme::text_secondary()
        };
        div()
            .id(SharedString::from(format!("mode-{label}")))
            .flex_1()
            .min_h(px(48.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded(px(14.0))
            .cursor_pointer()
            .text_color(color)
            .when(active, |option| option.bg(theme::primary()))
            .when(!active, |option| {
                option.hover(|s| s.bg(theme::white(0.06)).text_color(theme::foreground()))
            })
            .on_click(
                cx.listener(move |this, _, _, cx| this.edit(cx, |draft| draft.library.mode = mode)),
            )
            .child(icon(glyph, 18.0, color))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .line_height(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .line_height(px(16.0))
                            .font_weight(FontWeight::MEDIUM)
                            .opacity(0.75)
                            .child(description),
                    ),
            )
    });
    card()
        .child(title_block(
            "Display mode",
            "Choose how Playhead displays your music library.",
        ))
        .child(
            div()
                .mt(px(16.0))
                .flex()
                .gap(px(4.0))
                .rounded(px(16.0))
                .border_1()
                .border_color(theme::white(0.1))
                .bg(theme::black(0.15))
                .p(px(4.0))
                .children(buttons),
        )
        .into_any_element()
}

fn watched_folders(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let folders = this.library.read(cx).shell().folders.clone();
    let add = this.hooks.add_folder.clone();
    let rows: Vec<AnyElement> = if folders.is_empty() {
        let add = add.clone();
        vec![div()
            .id("folders-empty")
            .min_h(px(92.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .rounded(px(16.0))
            .border_1()
            .border_dashed()
            .border_color(theme::white(0.15))
            .bg(theme::white(0.03))
            .cursor_pointer()
            .hover(|s| s.border_color(theme::primary_alpha(0.45)))
            .on_click(move |_, window, cx| add(window, cx))
            .child(icon(Icon::FolderPlus, 18.0, theme::foreground()))
            .child(
                div()
                    .mt(px(8.0))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Drop folders here"),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::text_secondary())
                    .child("or click to choose from Finder"),
            )
            .into_any_element()]
    } else {
        folders
            .into_iter()
            .map(|folder| {
                let remove = this.hooks.remove_folder.clone();
                let id = folder.id.clone();
                div()
                    .min_h(px(48.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .rounded(px(16.0))
                    .border_1()
                    .border_color(theme::white(0.1))
                    .bg(theme::white(0.03))
                    .px(px(12.0))
                    .py(px(8.0))
                    .child(icon(Icon::FolderOpen, 18.0, theme::text_secondary()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.0))
                                    .line_height(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(folder.name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .mt(px(2.0))
                                    .text_size(px(11.0))
                                    .line_height(px(16.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme::text_secondary())
                                    .child(folder.path.clone()),
                            ),
                    )
                    .child(
                        div()
                            .font_family(theme::mono_family())
                            .text_size(px(11.0))
                            .text_color(theme::text_secondary())
                            .child(folder.track_ids.len().to_string()),
                    )
                    .child(
                        IconButton::new(SharedString::from(format!("remove-{id}")), Icon::X)
                            .icon_size(15.0)
                            .tooltip(format!("Remove {}", folder.name))
                            .on_click(move |_, window, cx| remove(id.clone(), window, cx)),
                    )
                    .into_any_element()
            })
            .collect()
    };
    card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .child(title_block(
                    "Watched folders",
                    "Playhead scans these folders and uses them in both modes.",
                ))
                .child(
                    div()
                        .id("add-folder")
                        .h(px(32.0))
                        .px(px(12.0))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.0))
                        .rounded_full()
                        .border_1()
                        .border_color(theme::white(0.1))
                        .bg(theme::white(0.045))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::text_secondary())
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::white(0.075)).text_color(theme::foreground()))
                        .on_click(move |_, window, cx| add(window, cx))
                        .child(icon(Icon::FolderPlus, 15.0, theme::text_secondary()))
                        .child("Add Folder"),
                ),
        )
        .child(
            div()
                .mt(px(16.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(rows),
        )
        .into_any_element()
}

fn file_formats(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let enabled = &this.draft.library.enabled_audio_extensions;
    let chips: Vec<AnyElement> = FILE_FORMATS
        .iter()
        .map(|&(extension, label)| {
            let checked = enabled.iter().any(|value| value == extension);
            div()
                .id(extension)
                .h(px(36.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .rounded(px(14.0))
                .border_1()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when(checked, |chip| {
                    chip.border_color(theme::primary_alpha(0.45))
                        .bg(theme::primary_alpha(0.15))
                })
                .when(!checked, |chip| {
                    chip.border_color(theme::white(0.1))
                        .bg(theme::white(0.035))
                        .text_color(theme::text_secondary())
                        .hover(|s| s.bg(theme::white(0.07)).text_color(theme::foreground()))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.edit(cx, |draft| draft.toggle_extension(extension))
                }))
                .child(label)
                .child(
                    div()
                        .size(px(16.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.0))
                        .border_1()
                        .when(checked, |box_| {
                            box_.border_color(theme::primary())
                                .bg(theme::primary())
                                .child(icon(Icon::Check, 12.0, theme::primary_foreground()))
                        })
                        .when(!checked, |box_| box_.border_color(theme::white(0.15))),
                )
                .into_any_element()
        })
        .collect();
    let mut grid = div().mt(px(16.0)).flex().flex_col().gap(px(8.0));
    let mut chips = chips.into_iter();
    loop {
        let row: Vec<AnyElement> = chips.by_ref().take(3).collect();
        if row.is_empty() {
            break;
        }
        grid = grid.child(
            div()
                .flex()
                .gap(px(8.0))
                .children(row.into_iter().map(|chip| div().flex_1().child(chip))),
        );
    }
    card()
        .child(title_block(
            "File formats",
            "Choose which audio files Playhead scans and shows in folders.",
        ))
        .child(grid)
        .into_any_element()
}

pub fn pane(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let changed = this.draft.library_changed(this.saved(cx));
    let mut cards = vec![display_mode(this, cx)];
    if this.draft.library.mode == LibraryMode::Folder {
        let entity = cx.entity();
        cards.push(
            switch_card(
                "show-subfolders",
                "Show subfolders",
                "Show a collapsible subfolder tree under each watched folder.",
                this.draft.library.show_subfolders,
                move |checked: &bool, _: &mut Window, cx: &mut App| {
                    let checked = *checked;
                    entity.update(cx, |this, cx| {
                        this.edit(cx, |draft| draft.library.show_subfolders = checked)
                    });
                },
            )
            .into_any_element(),
        );
    }
    cards.push(watched_folders(this, cx));
    let toast = this.hooks.toast.clone();
    cards.push(
        action_card(
            "analyze-audio",
            Some(Icon::AudioWaveform),
            "Analyze missing audio data",
            "Generate missing waveforms and BPM estimates. This can take a while with large \
             libraries or slower computers.",
            Box::new(move |_, window, cx| {
                toast(
                    (
                        "Library-wide audio analysis is not in this build yet.".into(),
                        Tone::Info,
                    ),
                    window,
                    cx,
                )
            }),
        )
        .into_any_element(),
    );
    let duplicates = this.hooks.find_duplicates.clone();
    cards.push(
        action_card(
            "find-duplicates",
            None,
            "Find duplicate tracks",
            "List tracks that appear more than once with the same artist, title and length.",
            Box::new(move |_, window, cx| duplicates(window, cx)),
        )
        .into_any_element(),
    );
    cards.push(file_formats(this, cx));
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(pane_body("library-pane", cards, true))
        .child(footer(
            footer_status("Library", changed),
            changed,
            Box::new(cx.listener(|this, _, _, cx| {
                let saved = this.saved(cx).clone();
                this.edit(cx, |draft| draft.reset_library(&saved));
            })),
            Box::new(cx.listener(|this, _, window, cx| {
                this.save(|draft, settings| draft.apply_library(settings), window, cx)
            })),
        ))
        .into_any_element()
}
