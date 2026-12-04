//! The open library: the SQLite store, the in-memory shell and the sidebar's counts.

use gpui_kit::{Context, EventEmitter};
use playhead_core::library::LibrarySummary;
use playhead_model::actions::{Change, Toast, Tone};
use playhead_model::paths::DataPaths;
use playhead_model::records::SelectedSource;
use playhead_model::shell::{LibraryShell, ShellKey};
use playhead_model::source;
use playhead_model::store::{FolderTreeNode, Store};

pub enum LibraryEvent {
    Toast(Toast),
    /// The selected source changed; the track list reloads.
    SourceChanged,
    /// Tracks were added, removed or edited; lists and counts reload.
    TracksChanged,
}

pub struct LibraryStore {
    store: Store,
    shell: LibraryShell,
    summary: LibrarySummary,
    folder_trees: Vec<FolderTreeNode>,
    paths: DataPaths,
}

impl EventEmitter<LibraryEvent> for LibraryStore {}

impl LibraryStore {
    pub fn open(paths: DataPaths) -> playhead_model::Result<Self> {
        let mut store = Store::open(&paths.library_db())?;
        let mut shell = store.load_shell()?;
        if source::normalize_for_mode(&mut shell) {
            store.save(&shell, &[ShellKey::SelectedSource])?;
        }
        let summary = store.summary()?;
        let folder_trees = store.folder_trees()?;
        Ok(Self {
            store,
            shell,
            summary,
            folder_trees,
            paths,
        })
    }

    pub fn shell(&self) -> &LibraryShell {
        &self.shell
    }

    pub fn paths(&self) -> &DataPaths {
        &self.paths
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn summary(&self) -> &LibrarySummary {
        &self.summary
    }

    pub fn folder_trees(&self) -> &[FolderTreeNode] {
        &self.folder_trees
    }

    /// Runs an action on the shell, saves what it changed and shows its toast.
    pub fn update(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut LibraryShell) -> Change,
    ) {
        let before = self.shell.selected_source.clone();
        let change = action(&mut self.shell);
        self.commit(change, cx);
        if self.shell.selected_source != before {
            cx.emit(LibraryEvent::SourceChanged);
        }
    }

    fn commit(&mut self, change: Change, cx: &mut Context<Self>) {
        if let Err(error) = self.store.save(&self.shell, &change.keys) {
            self.toast_error(format!("Could not save the library: {error}"), cx);
        }
        if change
            .keys
            .iter()
            .any(|key| matches!(key, ShellKey::Folders | ShellKey::FavoriteTrackIds))
        {
            self.refresh_counts();
        }
        if change.keys.contains(&ShellKey::Folders) {
            cx.emit(LibraryEvent::TracksChanged);
        }
        if let Some(toast) = change.toast {
            cx.emit(LibraryEvent::Toast(toast));
        }
        cx.notify();
    }

    pub fn select(&mut self, source: SelectedSource, cx: &mut Context<Self>) {
        if self.shell.selected_source.as_ref() == Some(&source) {
            return;
        }
        self.update(cx, |shell| {
            shell.selected_source = Some(source);
            Change::keys(&[ShellKey::SelectedSource])
        });
    }

    /// Saves session settings (selection, columns, queue) without a toast.
    pub fn update_session(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut LibraryShell)) {
        edit(&mut self.shell);
        self.commit(Change::keys(&[ShellKey::Settings]), cx);
    }

    pub fn refresh_counts(&mut self) {
        if let Ok(summary) = self.store.summary() {
            self.summary = summary;
        }
        if let Ok(trees) = self.store.folder_trees() {
            self.folder_trees = trees;
        }
    }

    pub fn toast_error(&self, text: String, cx: &mut Context<Self>) {
        cx.emit(LibraryEvent::Toast(Toast::Message {
            text,
            tone: Tone::Error,
        }));
    }
}
