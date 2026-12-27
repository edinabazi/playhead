//! Playhead in the macOS menu bar: an icon that opens the pocket player in a panel under it,
//! with a short native menu on right-click. It follows the playback and library stores.

#[cfg(target_os = "macos")]
mod panel;
#[cfg(target_os = "macos")]
mod status_item;

/// What the icon's tooltip and menu show (here and in the Windows tray), to skip updates that
/// change nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) struct MenuBarState {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub playing: bool,
    pub has_track: bool,
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
impl MenuBarState {
    pub fn of(playback: &crate::stores::PlaybackStore) -> Self {
        let track = playback.track();
        Self {
            title: track.map(|track| track.display_title().to_string()),
            artist: track.map(|track| track.display_artist().to_string()),
            playing: playback.is_playing_or_loading(),
            has_track: track.is_some(),
        }
    }

    /// "Title — Artist", the title alone, or the app's name while nothing is loaded.
    pub fn tooltip(&self) -> String {
        match (self.artist.as_deref(), self.title.as_deref()) {
            (Some(artist), Some(title)) if !artist.is_empty() => format!("{title} — {artist}"),
            (_, Some(title)) => title.to_string(),
            _ => "Playhead".to_string(),
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::MenuBarController;

#[cfg(not(target_os = "macos"))]
pub use other::MenuBarController;

/// Elsewhere the tray (Windows) does this job.
#[cfg(not(target_os = "macos"))]
mod other {
    use gpui_kit::{App, Entity};

    use crate::stores::{LibraryStore, PlaybackStore};

    pub struct MenuBarController;

    impl MenuBarController {
        pub fn start(
            _library: Entity<LibraryStore>,
            _playback: Entity<PlaybackStore>,
            _on_toggle_mini: std::rc::Rc<dyn Fn(&mut App)>,
            _cx: &mut App,
        ) -> Option<Entity<Self>> {
            None
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use futures::StreamExt;
    use gpui_kit::{App, AppContext, Context, Entity, Subscription, Task, WindowHandle};

    use super::panel::{self, Panel};
    use super::status_item::{Action, StatusItem};
    use super::MenuBarState;
    use crate::features::pocket::PocketEvent;
    use crate::stores::{LibraryStore, PlaybackStore};

    /// A click on the icon this soon after the panel closed for losing focus is the click that
    /// closed it: it leaves the panel closed instead of opening it again.
    const REOPEN_GUARD: Duration = Duration::from_millis(250);

    /// How long a change waits before the icon shows it. One of the first changes after launch
    /// holds up the main thread for about 100 ms while macOS redraws the icon, so it must not land
    /// on the play button's icon, which is still moving (0.18 s).
    const SETTLE: Duration = Duration::from_millis(350);

    pub struct MenuBarController {
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        item: StatusItem,
        last: MenuBarState,
        /// A change the icon does not show yet, and the timer that will show it.
        pending: Option<(MenuBarState, Task<()>)>,
        panel: Option<WindowHandle<Panel>>,
        closed_at: Rc<Cell<Option<Instant>>>,
        on_toggle_mini: Rc<dyn Fn(&mut App)>,
        _subscriptions: Vec<Subscription>,
    }

    impl MenuBarController {
        pub fn start(
            library: Entity<LibraryStore>,
            playback: Entity<PlaybackStore>,
            on_toggle_mini: Rc<dyn Fn(&mut App)>,
            cx: &mut App,
        ) -> Option<Entity<Self>> {
            let (item, mut actions) = StatusItem::install()?;
            let entity = cx.new(|cx| {
                let subscriptions = vec![
                    cx.observe(&playback, |this: &mut Self, _, cx| this.sync(cx)),
                    cx.observe(&library, |this: &mut Self, _, cx| this.sync(cx)),
                ];
                let mut this = Self {
                    library: library.clone(),
                    playback: playback.clone(),
                    item,
                    last: MenuBarState::default(),
                    pending: None,
                    panel: None,
                    closed_at: Rc::default(),
                    on_toggle_mini,
                    _subscriptions: subscriptions,
                };
                this.show(MenuBarState::of(playback.read(cx)));
                this
            });
            let controller = entity.downgrade();
            cx.spawn(async move |cx| {
                while let Some(action) = actions.next().await {
                    let handled = cx.update(|cx| {
                        controller
                            .update(cx, |this, cx| this.handle(action, cx))
                            .is_ok()
                    });
                    if !handled {
                        break;
                    }
                }
            })
            .detach();
            Some(entity)
        }

        fn handle(&mut self, action: Action, cx: &mut Context<Self>) {
            match action {
                Action::Clicked(anchor) => self.toggle_panel(anchor, cx),
                Action::TogglePlay => self.playback.update(cx, |playback, cx| playback.toggle(cx)),
                Action::Next => self
                    .playback
                    .update(cx, |playback, cx| playback.step(1, cx)),
                Action::Previous => self
                    .playback
                    .update(cx, |playback, cx| playback.step(-1, cx)),
                Action::ShowWindow => crate::platform::menu::reveal_main_window(cx),
                Action::MiniPlayer => self.open_mini(cx),
                Action::Quit => cx.quit(),
            }
        }

        fn open_mini(&mut self, cx: &mut App) {
            crate::platform::menu::reveal_main_window(cx);
            (self.on_toggle_mini)(cx);
        }

        fn close_panel(&mut self, cx: &mut App) -> bool {
            let Some(handle) = self.panel.take() else {
                return false;
            };
            handle
                .update(cx, |_, window, _| window.remove_window())
                .is_ok()
        }

        fn toggle_panel(&mut self, anchor: objc2_foundation::NSRect, cx: &mut Context<Self>) {
            if self.close_panel(cx) {
                return;
            }
            if self
                .closed_at
                .take()
                .is_some_and(|at| at.elapsed() < REOPEN_GUARD)
            {
                return;
            }
            let controller = cx.entity().downgrade();
            let on_event: panel::OnPocketEvent = Rc::new(move |event, cx| {
                let _ = controller.update(cx, |this, cx| {
                    this.panel = None;
                    match event {
                        PocketEvent::OpenApp => crate::platform::menu::reveal_main_window(cx),
                        PocketEvent::MiniPlayer => this.open_mini(cx),
                    }
                });
            });
            self.panel = panel::open(
                self.library.clone(),
                self.playback.clone(),
                anchor,
                self.closed_at.clone(),
                on_event,
                cx,
            );
        }

        fn sync(&mut self, cx: &mut Context<Self>) {
            let next = MenuBarState::of(self.playback.read(cx));
            if next == self.last {
                self.pending = None;
                return;
            }
            if self.pending.as_ref().is_some_and(|(state, _)| *state == next) {
                return;
            }
            let timer = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SETTLE).await;
                let _ = this.update(cx, |this, _| {
                    if let Some((state, _)) = this.pending.take() {
                        this.show(state);
                    }
                });
            });
            self.pending = Some((next, timer));
        }

        fn show(&mut self, state: MenuBarState) {
            if state != self.last {
                self.item.update(&state);
                self.last = state;
            }
        }
    }
}
