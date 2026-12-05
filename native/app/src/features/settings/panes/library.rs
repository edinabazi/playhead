//! Library: how it's listed, what gets scanned, the watched folders and network sources.

use gpui_kit::{div, px, Context, IntoElement, ParentElement, SharedString, Styled};
use playhead_model::records::{SelectedSource, SourceType};
use playhead_model::settings::{toggle_extension, LibraryMode, FILE_FORMATS};

use super::{choose, position, toggle};
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{
    button, row, section, segmented, switch, text, Item, Section,
};
use crate::theme;
use crate::widgets::chip::Chip;
use crate::widgets::icon::Icon;
use crate::widgets::{Button, ButtonVariant};

const MODE_WIDTH: f32 = 80.0;

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    vec![
        listing(this, cx),
        scanning(this, cx),
        care(cx),
        section("Watched folders", watched_folders(this, cx)),
        section("Network sources", network_sources(this, cx)),
    ]
}

fn listing(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Section {
    let library = this.saved(cx).library.clone();
    let modes = vec![LibraryMode::Library, LibraryMode::Folder];
    let mut items = vec![segmented(
        "display-mode",
        "List by",
        "Artist and album from your tags, or your folders as they are",
        ["Library", "Folder"],
        position(&modes, &library.mode),
        MODE_WIDTH,
        choose(cx, modes.clone(), |s, mode| s.library.mode = mode),
    )
    .also("display mode tags folders sidebar")];
    if library.mode == LibraryMode::Folder {
        items.push(switch(
            "show-subfolders",
            "Show subfolders",
            "A folder tree under each watched folder",
            library.show_subfolders,
            toggle(cx, |s, on| s.library.show_subfolders = on),
        ));
    }
    section("Listing", items)
}

/// The file formats as chips under the row's text. Leaving the dialog with others reads every
/// folder again.
fn formats(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Item {
    let enabled = this.saved(cx).library.enabled_audio_extensions.clone();
    let chips = FILE_FORMATS.iter().map(|&(extension, label)| {
        let on = enabled.iter().any(|value| value == extension);
        Chip::new(extension, label, on).on_click(cx.listener(move |this, _, _, cx| {
            this.set(cx, |s| toggle_extension(&mut s.library, extension))
        }))
    });
    let title = "File formats";
    let description = "Which audio files Playhead reads";
    let element = row(
        text(title, description).child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme::SPACE_2))
                .mt(px(theme::SPACE_4))
                .children(chips),
        ),
        None,
    );
    let names: Vec<&str> = FILE_FORMATS.iter().map(|&(_, label)| label).collect();
    Item::new(title, description, element).also(&names.join(" "))
}

fn scanning(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Section {
    let library = this.saved(cx).library.clone();
    section(
        "Scanning",
        vec![
            formats(this, cx),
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

/// Where the care tools went: a page of their own in the sidebar.
fn care(cx: &mut Context<SettingsDialog>) -> Section {
    let entity = cx.entity();
    section(
        "Library care",
        vec![button(
            "open-library-health",
            "Library health",
            "Duplicates, missing files, lossless checks and analysis, on their own page",
            "Open",
            ButtonVariant::Secondary,
            Box::new(move |_, window, cx| {
                entity.update(cx, |this, cx| {
                    let page = SelectedSource::new(SourceType::LibraryHealth, None);
                    this.library
                        .update(cx, |library, cx| library.select(page, cx));
                    this.close(window, cx);
                })
            }),
        )
        .also("duplicates missing files relink lossless fake flac analyse analysis bpm waveform")],
    )
}

fn count(n: usize, one: &str, many: &str, none: &str) -> String {
    match n {
        0 => none.to_string(),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

fn watched_folders(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Item> {
    let folders = this.library.read(cx).shell().folders.clone();
    let add = this.hooks.add_folder.clone();
    let title = count(folders.len(), "folder", "folders", "No folders yet");
    let description = "Watched for new files in either listing";
    let add_button = Button::new("add-folder", "Add folder")
        .variant(ButtonVariant::Secondary)
        .leading(Icon::FolderPlus)
        .on_click(move |_, window, cx| add(window, cx));
    let mut items = vec![Item::new(
        "Watched folders",
        description,
        row(
            text(title, description),
            Some(add_button.into_any_element()),
        ),
    )
    .also("add folder music")];
    items.extend(folders.into_iter().map(|folder| {
        let remove = this.hooks.remove_folder.clone();
        let id = folder.id.clone();
        let tracks = count(folder.track_ids.len(), "track", "tracks", "0 tracks");
        button(
            SharedString::from(format!("remove-{id}")),
            &folder.name,
            &format!("{} · {tracks}", folder.path),
            "Remove",
            ButtonVariant::Danger,
            Box::new(move |_, window, cx| remove(id.clone(), window, cx)),
        )
    }));
    items
}

fn network_sources(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Item> {
    let servers = this.library.read(cx).network_servers().to_vec();
    let add = this.hooks.add_network_source.clone();
    let title = count(
        servers.len(),
        "network source",
        "network sources",
        "No network sources yet",
    );
    let description = "Subsonic, Navidrome, Jellyfin, WebDAV, SMB, or direct stream URLs";
    let add_button = Button::new("add-network-source", "Add source")
        .variant(ButtonVariant::Secondary)
        .leading(Icon::Globe)
        .on_click(move |_, window, cx| add(window, cx));
    let mut items = vec![Item::new(
        "Network sources",
        description,
        row(
            text(title, description),
            Some(add_button.into_any_element()),
        ),
    )
    .also("server stream nas")];
    items.extend(servers.into_iter().map(|server| {
        let sync = this.hooks.sync_network_source.clone();
        let remove = this.hooks.remove_network_source.clone();
        let (sync_id, remove_id) = (server.id.clone(), server.id.clone());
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
        let description = format!("{} · {}", server.kind.label(), server.url);
        Item::new(
            &server.name,
            &description,
            row(
                text(server.name.clone(), description.clone()),
                Some(controls.into_any_element()),
            ),
        )
    }));
    items
}
