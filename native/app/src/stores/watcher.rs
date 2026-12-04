//! Watching the library folders (`folder-watcher.ts` and the `onFolderChanged` effect in
//! `App.tsx`): the core watcher reports a folder after 650 ms without changes, and that folder is
//! rescanned once no other scan is running.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use futures::channel::mpsc::{unbounded, UnboundedReceiver};
use futures::StreamExt;
use gpui_kit::{AsyncApp, Context, Entity, Subscription, Task, WeakEntity};
use playhead_core::watch::{LibraryWatcher, WatchedFolder};

use super::{LibraryStore, ScanEvent, ScanKind, ScanStore};

/// Electron's `notifyDelayMs`.
const QUIET_PERIOD: Duration = Duration::from_millis(650);

/// What the watcher was started with; a change restarts it.
#[derive(Clone, Default, PartialEq)]
struct Signature {
    folders: Vec<(String, String)>,
    extensions: Vec<String>,
}

pub struct FolderWatcher {
    library: Entity<LibraryStore>,
    scan: Entity<ScanStore>,
    watcher: Option<LibraryWatcher>,
    signature: Option<Signature>,
    /// Folder ids that changed and wait for a rescan.
    pending: BTreeSet<String>,
    _events: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl FolderWatcher {
    pub fn new(
        library: Entity<LibraryStore>,
        scan: Entity<ScanStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe(&library, |this: &mut Self, _, cx| this.sync(cx)),
            cx.subscribe(&scan, |this: &mut Self, _, event, cx| {
                if matches!(event, ScanEvent::Finished(_) | ScanEvent::Failed(_)) {
                    this.rescan_pending(cx);
                }
            }),
        ];
        let mut this = Self {
            library,
            scan,
            watcher: None,
            signature: None,
            pending: BTreeSet::new(),
            _events: None,
            _subscriptions: subscriptions,
        };
        this.sync(cx);
        this
    }

    /// Starts, restarts or stops watching to match the settings and folders.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let shell = self.library.read(cx).shell();
        let wanted = shell.settings.library.watch_folders && !shell.folders.is_empty();
        let signature = wanted.then(|| {
            let mut folders: Vec<(String, String)> = shell
                .folders
                .iter()
                .map(|folder| (folder.id.clone(), folder.path.clone()))
                .collect();
            folders.sort();
            let mut extensions: Vec<String> = shell
                .settings
                .library
                .enabled_audio_extensions
                .iter()
                .map(|extension| extension.to_lowercase())
                .collect();
            extensions.sort();
            Signature {
                folders,
                extensions,
            }
        });
        if signature == self.signature {
            return;
        }
        self.watcher = None;
        self._events = None;
        self.signature = signature.clone();
        let Some(signature) = signature else { return };
        let (sender, receiver) = unbounded::<String>();
        let folders = signature
            .folders
            .iter()
            .map(|(id, path)| WatchedFolder {
                id: id.clone(),
                path: path.into(),
            })
            .collect();
        let on_change = Arc::new(move |folder_id: String| {
            let _ = sender.unbounded_send(folder_id);
        });
        match LibraryWatcher::start(folders, signature.extensions, QUIET_PERIOD, on_change) {
            Ok(watcher) => {
                self.watcher = Some(watcher);
                self._events =
                    Some(cx.spawn(async move |this, cx| listen(this, receiver, cx).await));
            }
            Err(error) => log::warn!("folder watching is not available: {error}"),
        }
    }

    fn changed(&mut self, folder_id: String, cx: &mut Context<Self>) {
        self.pending.insert(folder_id);
        self.rescan_pending(cx);
    }

    fn rescan_pending(&mut self, cx: &mut Context<Self>) {
        if self.pending.is_empty() || self.scan.read(cx).running() {
            return;
        }
        let shell = self.library.read(cx).shell();
        let paths: Vec<String> = std::mem::take(&mut self.pending)
            .iter()
            .filter_map(|id| shell.folders.iter().find(|folder| &folder.id == id))
            .map(|folder| folder.path.clone())
            .collect();
        self.scan
            .update(cx, |scan, cx| scan.scan(paths, ScanKind::Watch, cx));
    }
}

async fn listen(
    this: WeakEntity<FolderWatcher>,
    mut receiver: UnboundedReceiver<String>,
    cx: &mut AsyncApp,
) {
    while let Some(folder_id) = receiver.next().await {
        if this
            .update(cx, |this, cx| this.changed(folder_id, cx))
            .is_err()
        {
            break;
        }
    }
}
