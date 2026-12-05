//! The Library pane: Display (the mode), Files (formats, subfolders, duplicates, analysis) and
//! Watched folders, each a heading over floating rows.

use gpui_kit::{
    div, px, AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled, Window,
};
use playhead_model::settings::{footer_status, LibraryMode, FILE_FORMATS};

use super::analysis::analysis_row;
use super::dialog::SettingsDialog;
use super::panes::pane;
use super::rows::{body, button_row, footer, row, section, segmented_row, switch_row, text};
use crate::theme;
use crate::widgets::chip::Chip;
use crate::widgets::icon::Icon;
use crate::widgets::{Button, ButtonVariant};

const MODES: [(LibraryMode, &str); 2] = [
    (LibraryMode::Library, "Library"),
    (LibraryMode::Folder, "Folder"),
];
const MODE_WIDTH: f32 = 80.0;

fn display(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let current = MODES
        .iter()
        .position(|&(mode, _)| mode == this.draft.library.mode)
        .unwrap_or(0);
    let entity = cx.entity();
    let mode = segmented_row(
        "display-mode",
        "Display mode",
        "How the sidebar lists your music",
        MODES.map(|(_, label)| label),
        current,
        MODE_WIDTH,
        move |index: usize, _: &mut Window, cx: &mut App| {
            let mode = MODES[index].0;
            entity.update(cx, |this, cx| {
                this.edit(cx, |draft| draft.library.mode = mode)
            });
        },
    );
    section("Display", vec![mode]).into_any_element()
}

/// The file formats as chips under the row's text.
fn formats(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let enabled = &this.draft.library.enabled_audio_extensions;
    let chips = FILE_FORMATS.iter().map(|&(extension, label)| {
        let on = enabled.iter().any(|value| value == extension);
        Chip::new(extension, label, on).on_click(cx.listener(move |this, _, _, cx| {
            this.edit(cx, |draft| draft.toggle_extension(extension))
        }))
    });
    row(
        text("File formats", "Which audio files Playhead scans").child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme::SPACE_2))
                .mt(px(theme::SPACE_4))
                .children(chips),
        ),
        None,
    )
    .into_any_element()
}

fn files(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let mut rows = vec![formats(this, cx)];
    if this.draft.library.mode == LibraryMode::Folder {
        let entity = cx.entity();
        rows.push(switch_row(
            "show-subfolders",
            "Show subfolders",
            "A folder tree under each watched folder",
            this.draft.library.show_subfolders,
            move |checked: &bool, _: &mut Window, cx: &mut App| {
                let checked = *checked;
                entity.update(cx, |this, cx| {
                    this.edit(cx, |draft| draft.library.show_subfolders = checked)
                });
            },
        ));
    }
    let duplicates = this.hooks.find_duplicates.clone();
    rows.push(button_row(
        "find-duplicates",
        "Find duplicate tracks",
        "Compare quality and clean up copies",
        "Find",
        ButtonVariant::Secondary,
        Box::new(move |_, window, cx| duplicates(window, cx)),
    ));
    let missing = this.hooks.find_missing_files.clone();
    rows.push(button_row(
        "find-missing-files",
        "Find missing files",
        "Relink moved files without losing playlists or hot cues",
        "Scan",
        ButtonVariant::Secondary,
        Box::new(move |_, window, cx| missing(window, cx)),
    ));
    let lossless = this.hooks.check_lossless.clone();
    rows.push(button_row(
        "check-lossless",
        "Check lossless files",
        "Find FLAC and WAV files that were made from MP3s",
        "Check",
        ButtonVariant::Secondary,
        Box::new(move |_, window, cx| lossless(window, cx)),
    ));
    rows.push(analysis_row(this, cx));
    section("Files", rows).into_any_element()
}

fn watched_folders(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let folders = this.library.read(cx).shell().folders.clone();
    let add = this.hooks.add_folder.clone();
    let count = match folders.len() {
        0 => "No folders yet".to_string(),
        1 => "1 folder".to_string(),
        n => format!("{n} folders"),
    };
    let add_button = Button::new("add-folder", "Add folder")
        .variant(ButtonVariant::Secondary)
        .leading(Icon::FolderPlus)
        .on_click(move |_, window, cx| add(window, cx));
    let mut rows = vec![row(
        text(count, "Scanned in both display modes"),
        Some(add_button.into_any_element()),
    )
    .into_any_element()];
    rows.extend(folders.into_iter().map(|folder| {
        let remove = this.hooks.remove_folder.clone();
        let id = folder.id.clone();
        let tracks = match folder.track_ids.len() {
            1 => "1 track".to_string(),
            n => format!("{n} tracks"),
        };
        button_row(
            SharedString::from(format!("remove-{id}")),
            folder.name.clone(),
            format!("{} · {tracks}", folder.path),
            "Remove",
            ButtonVariant::Danger,
            Box::new(move |_, window, cx| remove(id.clone(), window, cx)),
        )
    }));
    section("Watched folders", rows).into_any_element()
}

fn network_sources(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let servers = this.library.read(cx).network_servers().to_vec();
    let add = this.hooks.add_network_source.clone();
    let count = match servers.len() {
        0 => "No network sources yet".to_string(),
        1 => "1 network source".to_string(),
        n => format!("{n} network sources"),
    };
    let add_button = Button::new("add-network-source", "Add source")
        .variant(ButtonVariant::Secondary)
        .leading(Icon::Globe)
        .on_click(move |_, window, cx| add(window, cx));
    let mut rows = vec![row(
        text(
            count,
            "Subsonic, Navidrome, Jellyfin, WebDAV, SMB, or direct stream URLs",
        ),
        Some(add_button.into_any_element()),
    )
    .into_any_element()];
    rows.extend(servers.into_iter().map(|server| {
        let sync = this.hooks.sync_network_source.clone();
        let remove = this.hooks.remove_network_source.clone();
        let sync_id = server.id.clone();
        let remove_id = server.id.clone();
        let controls = div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_2))
            .child(
                Button::new(
                    SharedString::from(format!("sync-net-{}", server.id)),
                    "Sync",
                )
                .variant(ButtonVariant::Secondary)
                .on_click(move |_, window, cx| sync(sync_id.clone(), window, cx)),
            )
            .child(
                Button::new(
                    SharedString::from(format!("remove-net-{}", server.id)),
                    "Remove",
                )
                .variant(ButtonVariant::Danger)
                .on_click(move |_, window, cx| remove(remove_id.clone(), window, cx)),
            );
        row(
            text(
                server.name.clone(),
                format!("{} · {}", server.kind.label(), server.url),
            ),
            Some(controls.into_any_element()),
        )
        .into_any_element()
    }));
    section("Network sources", rows).into_any_element()
}

pub fn pane_view(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let changed = this.draft.library_changed(this.saved(cx));
    let sections = vec![
        display(this, cx),
        files(this, cx),
        watched_folders(this, cx),
        network_sources(this, cx),
    ];
    pane(
        body("library-pane", sections),
        footer(
            footer_status("Library", changed),
            changed,
            Box::new(cx.listener(|this, _, _, cx| {
                let saved = this.saved(cx).clone();
                this.edit(cx, |draft| draft.reset_library(&saved));
            })),
            Box::new(cx.listener(|this, _, window, cx| {
                this.save(|draft, settings| draft.apply_library(settings), window, cx)
            })),
        ),
    )
}
