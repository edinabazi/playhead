//! Native macOS menu bar mini-controller (`NSStatusBar` + `NSMenu`).
//!
//! Puts a crisp template waveform icon in the macOS menu bar with a live-updating playback menu
//! (now playing title/artist, Play/Pause, Next, Previous, Love/Unlove, Show Playhead, Toggle Mini
//! Player, Quit) so playback stays one click away from any app.

use gpui_kit::{App, AppContext, Context, Entity, Subscription};

use crate::stores::{LibraryStore, PlaybackStore};

/// Snapshot of what the menu bar shows, used to avoid redundant AppKit updates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct MenuBarState {
    title: Option<String>,
    artist: Option<String>,
    playing: bool,
    has_track: bool,
    loved: bool,
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;

    use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuItem, NSStatusBar,
        NSStatusItem, NSVariableStatusItemLength,
    };
    use objc2_foundation::{NSObject, NSObjectProtocol, NSString};

    use super::MenuBarState;

    pub const TAG_TOGGLE_PLAY: isize = 1;
    pub const TAG_NEXT: isize = 2;
    pub const TAG_PREVIOUS: isize = 3;
    pub const TAG_TOGGLE_LOVE: isize = 4;
    pub const TAG_SHOW_WINDOW: isize = 5;
    pub const TAG_TOGGLE_MINI: isize = 6;
    pub const TAG_QUIT: isize = 7;

    #[derive(Clone, Copy, Debug)]
    pub enum MenuBarAction {
        TogglePlay,
        Next,
        Previous,
        ToggleLove,
        ShowWindow,
        ToggleMiniPlayer,
        Quit,
    }

    pub struct TargetIvars {
        sender: RefCell<Option<UnboundedSender<MenuBarAction>>>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "PlayheadMenuBarTarget"]
        #[ivars = TargetIvars]
        pub struct MenuBarTarget;

        unsafe impl NSObjectProtocol for MenuBarTarget {}

        impl MenuBarTarget {
            #[unsafe(method(handleMenuAction:))]
            fn handle_menu_action(&self, sender: *mut AnyObject) {
                if sender.is_null() {
                    return;
                }
                let tag: isize = unsafe { msg_send![sender, tag] };
                let action = match tag {
                    TAG_TOGGLE_PLAY => MenuBarAction::TogglePlay,
                    TAG_NEXT => MenuBarAction::Next,
                    TAG_PREVIOUS => MenuBarAction::Previous,
                    TAG_TOGGLE_LOVE => MenuBarAction::ToggleLove,
                    TAG_SHOW_WINDOW => MenuBarAction::ShowWindow,
                    TAG_TOGGLE_MINI => MenuBarAction::ToggleMiniPlayer,
                    TAG_QUIT => MenuBarAction::Quit,
                    _ => return,
                };
                if let Some(tx) = self.ivars().sender.borrow().as_ref() {
                    let _ = tx.unbounded_send(action);
                }
            }
        }
    );

    impl MenuBarTarget {
        fn new(mtm: MainThreadMarker, sender: UnboundedSender<MenuBarAction>) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(TargetIvars {
                sender: RefCell::new(Some(sender)),
            });
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct StatusBarHandle {
        status_item: Retained<NSStatusItem>,
        _target: Retained<MenuBarTarget>,
        header_title: Retained<NSMenuItem>,
        header_artist: Retained<NSMenuItem>,
        play_pause: Retained<NSMenuItem>,
        next_item: Retained<NSMenuItem>,
        prev_item: Retained<NSMenuItem>,
        love_item: Retained<NSMenuItem>,
    }

    fn make_item(
        mtm: MainThreadMarker,
        title: &str,
        tag: isize,
        target: &MenuBarTarget,
    ) -> Retained<NSMenuItem> {
        let ns_title = NSString::from_str(title);
        let empty = NSString::from_str("");
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &ns_title,
                Some(sel!(handleMenuAction:)),
                &empty,
            )
        };
        unsafe {
            item.setTarget(Some(target));
        }
        item.setTag(tag);
        item
    }

    fn make_label(mtm: MainThreadMarker, title: &str) -> Retained<NSMenuItem> {
        let ns_title = NSString::from_str(title);
        let empty = NSString::from_str("");
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &ns_title,
                None,
                &empty,
            )
        };
        item.setEnabled(false);
        item
    }

    pub fn install() -> Option<(StatusBarHandle, UnboundedReceiver<MenuBarAction>)> {
        let mtm = MainThreadMarker::new()?;
        let (tx, rx) = unbounded();
        let target = MenuBarTarget::new(mtm, tx);

        let bar = NSStatusBar::systemStatusBar();
        let status_item = bar.statusItemWithLength(NSVariableStatusItemLength);

        if let Some(button) = status_item.button(mtm) {
            let symbol_name = NSString::from_str("waveform");
            let accessibility = NSString::from_str("Playhead");
            if let Some(image) =
                NSImage::imageWithSystemSymbolName_accessibilityDescription(&symbol_name, Some(&accessibility))
            {
                image.setTemplate(true);
                button.setImage(Some(&image));
            } else {
                button.setTitle(&NSString::from_str("♪"));
            }
            button.setToolTip(Some(&NSString::from_str("Playhead")));
        }

        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);

        let header_title = make_label(mtm, "Not Playing");
        let header_artist = make_label(mtm, "");
        header_artist.setHidden(true);

        let play_pause = make_item(mtm, "Play", TAG_TOGGLE_PLAY, &target);
        let next_item = make_item(mtm, "Next Track", TAG_NEXT, &target);
        let prev_item = make_item(mtm, "Previous Track", TAG_PREVIOUS, &target);
        let love_item = make_item(mtm, "Love Track", TAG_TOGGLE_LOVE, &target);
        play_pause.setEnabled(false);
        next_item.setEnabled(false);
        prev_item.setEnabled(false);
        love_item.setEnabled(false);

        let show_item = make_item(mtm, "Show Playhead", TAG_SHOW_WINDOW, &target);
        let mini_item = make_item(mtm, "Toggle Mini Player", TAG_TOGGLE_MINI, &target);
        let quit_item = make_item(mtm, "Quit Playhead", TAG_QUIT, &target);

        menu.addItem(&header_title);
        menu.addItem(&header_artist);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&play_pause);
        menu.addItem(&next_item);
        menu.addItem(&prev_item);
        menu.addItem(&love_item);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&show_item);
        menu.addItem(&mini_item);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&quit_item);

        status_item.setMenu(Some(&menu));

        Some((
            StatusBarHandle {
                status_item,
                _target: target,
                header_title,
                header_artist,
                play_pause,
                next_item,
                prev_item,
                love_item,
            },
            rx,
        ))
    }

    pub fn update(handle: &StatusBarHandle, state: &MenuBarState) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if let Some(title) = state.title.as_deref() {
            let prefix = if state.playing { "▶ " } else { "❚❚ " };
            handle
                .header_title
                .setTitle(&NSString::from_str(&format!("{prefix}{title}")));
        } else {
            handle
                .header_title
                .setTitle(&NSString::from_str("Not Playing"));
        }

        if let Some(artist) = state.artist.as_deref().filter(|a| !a.is_empty()) {
            handle.header_artist.setTitle(&NSString::from_str(artist));
            handle.header_artist.setHidden(false);
        } else {
            handle.header_artist.setHidden(true);
        }

        handle.play_pause.setTitle(&NSString::from_str(if state.playing {
            "Pause"
        } else {
            "Play"
        }));
        handle.play_pause.setEnabled(state.has_track);
        handle.next_item.setEnabled(state.has_track);
        handle.prev_item.setEnabled(state.has_track);

        handle.love_item.setTitle(&NSString::from_str(if state.loved {
            "Loved"
        } else {
            "Love Track"
        }));
        handle.love_item.setState(if state.loved {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        handle.love_item.setEnabled(state.has_track);

        if let Some(button) = handle.status_item.button(mtm) {
            let tooltip = match (state.artist.as_deref(), state.title.as_deref()) {
                (Some(artist), Some(title)) if !artist.is_empty() => {
                    format!("Playhead — {artist} · {title}")
                }
                (_, Some(title)) => format!("Playhead — {title}"),
                _ => "Playhead".to_string(),
            };
            button.setToolTip(Some(&NSString::from_str(&tooltip)));
        }
    }

    impl Drop for StatusBarHandle {
        fn drop(&mut self) {
            if MainThreadMarker::new().is_some() {
                NSStatusBar::systemStatusBar().removeStatusItem(&self.status_item);
            }
        }
    }
}

pub struct MenuBarController {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    last: MenuBarState,
    #[cfg(target_os = "macos")]
    handle: mac::StatusBarHandle,
    _subscriptions: Vec<Subscription>,
}

impl MenuBarController {
    #[cfg(target_os = "macos")]
    pub fn start(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        on_toggle_mini: std::rc::Rc<dyn Fn(&mut App)>,
        cx: &mut App,
    ) -> Option<Entity<Self>> {
        use futures::StreamExt;

        let (handle, mut rx) = mac::install()?;
        let entity = cx.new(|cx| {
            let subs = vec![
                cx.observe(&playback, |this: &mut Self, _, cx| this.sync(cx)),
                cx.observe(&library, |this: &mut Self, _, cx| this.sync(cx)),
            ];
            let mut controller = Self {
                library: library.clone(),
                playback: playback.clone(),
                last: MenuBarState::default(),
                handle,
                _subscriptions: subs,
            };
            controller.sync(cx);
            controller
        });

        let pb = playback.clone();
        let lib = library.clone();
        cx.spawn(async move |cx| {
            while let Some(action) = rx.next().await {
                cx.update(|cx| match action {
                    mac::MenuBarAction::TogglePlay => {
                        pb.update(cx, |playback, cx| playback.toggle(cx));
                    }
                    mac::MenuBarAction::Next => {
                        pb.update(cx, |playback, cx| playback.step(1, cx));
                    }
                    mac::MenuBarAction::Previous => {
                        pb.update(cx, |playback, cx| playback.step(-1, cx));
                    }
                    mac::MenuBarAction::ToggleLove => {
                        let track_id = pb.read(cx).track().map(|t| t.id.clone());
                        if let Some(id) = track_id {
                            lib.update(cx, |library, cx| {
                                library.update(cx, |shell| {
                                    playhead_model::actions::toggle_favorite(shell, &id)
                                })
                            });
                        }
                    }
                    mac::MenuBarAction::ShowWindow => {
                        cx.activate(true);
                    }
                    mac::MenuBarAction::ToggleMiniPlayer => {
                        cx.activate(true);
                        on_toggle_mini(cx);
                    }
                    mac::MenuBarAction::Quit => {
                        cx.quit();
                    }
                });
            }
        })
        .detach();

        Some(entity)
    }

    #[cfg(not(target_os = "macos"))]
    pub fn start(
        _library: Entity<LibraryStore>,
        _playback: Entity<PlaybackStore>,
        _on_toggle_mini: std::rc::Rc<dyn Fn(&mut App)>,
        _cx: &mut App,
    ) -> Option<Entity<Self>> {
        None
    }

    #[cfg(target_os = "macos")]
    fn sync(&mut self, cx: &mut Context<Self>) {
        let pb = self.playback.read(cx);
        let track = pb.track();
        let next = MenuBarState {
            title: track.map(|t| t.display_title().to_string()),
            artist: track.map(|t| t.display_artist().to_string()),
            playing: pb.is_playing(),
            has_track: track.is_some(),
            loved: track.is_some_and(|t| self.library.read(cx).is_favorite(&t.id)),
        };
        if next != self.last {
            mac::update(&self.handle, &next);
            self.last = next;
        }
    }
}
