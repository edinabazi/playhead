//! Reading the colours a Linux desktop offers, and reading them again whenever it writes them.
//! `theme::desktop` turns them into a palette. Observers follow the theme when this notifies.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::channel::mpsc::unbounded;
use futures::StreamExt;
use gpui_kit::{Context, Entity, Subscription, Task};
use playhead_core::desktop_colors::{self, DesktopColors};
use playhead_core::watch::FileWatcher;
use playhead_model::settings::ThemePreference;

use super::LibraryStore;
use crate::theme;

/// A desktop fading to a new wallpaper's colours writes a few times in a row.
const QUIET_PERIOD: Duration = Duration::from_millis(200);

pub struct DesktopColorsStore {
    path: Option<PathBuf>,
    colors: Option<DesktopColors>,
    watcher: Option<FileWatcher>,
    _events: Option<Task<()>>,
    _library: Subscription,
}

impl DesktopColorsStore {
    pub fn new(library: Entity<LibraryStore>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&library, |this: &mut Self, library, cx| {
            this.watch(&library, cx);
        });
        let mut this = Self {
            path: desktop_colors::path(),
            colors: None,
            watcher: None,
            _events: None,
            _library: subscription,
        };
        this.read();
        this.watch(&library, cx);
        this
    }

    /// Reads the file, and returns whether it offers anything new.
    fn read(&mut self) -> bool {
        let colors = self.path.as_deref().and_then(desktop_colors::read);
        if colors == self.colors {
            return false;
        }
        theme::desktop::offer(colors.clone());
        self.colors = colors;
        true
    }

    /// Starts watching once it matters: the desktop offers colours, or its theme is the chosen
    /// one. Everywhere else nothing is watched.
    fn watch(&mut self, library: &Entity<LibraryStore>, cx: &mut Context<Self>) {
        let chosen =
            library.read(cx).shell().settings.appearance.theme == ThemePreference::Desktop;
        if self.watcher.is_some() || !(chosen || self.colors.is_some()) {
            return;
        }
        let Some(path) = self.path.clone() else {
            return;
        };
        let Some(folder) = path.parent().map(PathBuf::from) else {
            return;
        };
        let (sender, mut receiver) = unbounded();
        let watcher = FileWatcher::start(
            vec![folder],
            vec![path],
            None,
            None,
            QUIET_PERIOD,
            Arc::new(move |_| {
                let _ = sender.unbounded_send(());
            }),
        );
        match watcher {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(error) => {
                log::warn!("could not watch the desktop's colours: {error}");
                self.path = None;
                return;
            }
        }
        self._events = Some(cx.spawn(async move |this, cx| {
            while receiver.next().await.is_some() {
                let updated = this.update(cx, |this, cx| {
                    if this.read() {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        }));
    }
}
