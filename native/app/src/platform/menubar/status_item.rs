//! The menu bar icon itself (`NSStatusItem`), macOS only. A click opens the pocket player under
//! it; a right-click or Control-click opens a short native menu. The icon dims while nothing
//! plays, and its tooltip names the track.

use std::cell::RefCell;

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{NSData, NSObject, NSObjectProtocol, NSRect, NSString};

/// `NSEventTypeRightMouseUp`, and `NSEventModifierFlagControl`.
const RIGHT_MOUSE_UP: usize = 4;
const CONTROL_KEY: usize = 1 << 18;
/// `NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp`.
const CLICK_MASK: u64 = (1 << 2) | (1 << 4);

#[derive(Clone, Copy, Debug)]
pub enum Action {
    /// The icon was clicked, at this frame (AppKit screen coordinates).
    Clicked(NSRect),
    TogglePlay,
    Next,
    Previous,
    ShowWindow,
    MiniPlayer,
    Quit,
}

const TAGS: [(isize, Action); 6] = [
    (1, Action::TogglePlay),
    (2, Action::Next),
    (3, Action::Previous),
    (4, Action::ShowWindow),
    (5, Action::MiniPlayer),
    (6, Action::Quit),
];

pub struct TargetIvars {
    sender: RefCell<Option<UnboundedSender<Action>>>,
    menu: RefCell<Option<Retained<NSMenu>>>,
    item: RefCell<Option<Retained<NSStatusItem>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PlayheadStatusItemTarget"]
    #[ivars = TargetIvars]
    pub struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(statusClicked:))]
        fn status_clicked(&self, _sender: *mut AnyObject) {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let app = NSApplication::sharedApplication(mtm);
            // SAFETY: plain getters on the event AppKit is dispatching right now.
            let secondary = unsafe {
                let event: *mut AnyObject = msg_send![&*app, currentEvent];
                !event.is_null() && {
                    let kind: usize = msg_send![event, type];
                    let flags: usize = msg_send![event, modifierFlags];
                    kind == RIGHT_MOUSE_UP || flags & CONTROL_KEY != 0
                }
            };
            let item = self.ivars().item.borrow().clone();
            let Some(item) = item else { return };
            if secondary {
                if let Some(menu) = self.ivars().menu.borrow().as_ref() {
                    // SAFETY: shows the menu under the icon; deprecated, still the documented way
                    // to pop a status item's menu from its own action.
                    unsafe {
                        let _: () = msg_send![&*item, popUpStatusItemMenu: &**menu];
                    }
                }
                return;
            }
            let frame = item
                .button(mtm)
                .and_then(|button| button.window())
                .map(|window| window.frame());
            if let Some(frame) = frame {
                self.send(Action::Clicked(frame));
            }
        }

        #[unsafe(method(menuChose:))]
        fn menu_chose(&self, sender: *mut AnyObject) {
            if sender.is_null() {
                return;
            }
            // SAFETY: the sender is one of our menu items.
            let tag: isize = unsafe { msg_send![sender, tag] };
            if let Some((_, action)) = TAGS.iter().find(|(t, _)| *t == tag) {
                self.send(*action);
            }
        }
    }
);

impl Target {
    fn send(&self, action: Action) {
        if let Some(tx) = self.ivars().sender.borrow().as_ref() {
            let _ = tx.unbounded_send(action);
        }
    }
}

pub struct StatusItem {
    item: Retained<NSStatusItem>,
    target: Retained<Target>,
    play_pause: Retained<NSMenuItem>,
    next: Retained<NSMenuItem>,
    previous: Retained<NSMenuItem>,
    last: RefCell<Option<super::MenuBarState>>,
}

fn menu_item(
    mtm: MainThreadMarker,
    title: &str,
    tag: isize,
    target: &Target,
) -> Retained<NSMenuItem> {
    // SAFETY: a plain menu item whose action goes to our target, which outlives the menu.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            Some(sel!(menuChose:)),
            &NSString::from_str(""),
        )
    };
    unsafe { item.setTarget(Some(target)) };
    item.setTag(tag);
    item
}

/// The app icon's waveform and marker, drawn small by `scripts/menubar-icon.py`: a template
/// image with 1x and 2x representations, which macOS tints for light and dark menu bars.
fn icon(mtm: MainThreadMarker) -> Option<Retained<NSImage>> {
    let bytes = include_bytes!("../../../assets/images/menubar-icon.tiff");
    let data = NSData::with_bytes(bytes);
    let image = NSImage::initWithData(mtm.alloc(), &data)?;
    image.setAccessibilityDescription(Some(&NSString::from_str("Playhead")));
    Some(image)
}

impl StatusItem {
    pub fn install() -> Option<(Self, UnboundedReceiver<Action>)> {
        let mtm = MainThreadMarker::new()?;
        let (tx, rx) = unbounded();
        let target = Target::alloc(mtm).set_ivars(TargetIvars {
            sender: RefCell::new(Some(tx)),
            menu: RefCell::new(None),
            item: RefCell::new(None),
        });
        // SAFETY: NSObject's designated initializer.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };

        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let button = item.button(mtm)?;
        match icon(mtm) {
            Some(image) => {
                image.setTemplate(true);
                button.setImage(Some(&image));
            }
            None => button.setTitle(&NSString::from_str("♪")),
        }
        button.setToolTip(Some(&NSString::from_str("Playhead")));
        // SAFETY: the button sends its action to our target on left and right mouse up.
        unsafe {
            button.setTarget(Some(&target));
            button.setAction(Some(sel!(statusClicked:)));
            let _: isize = msg_send![&*button, sendActionOn: CLICK_MASK];
        }

        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let play_pause = menu_item(mtm, "Play", 1, &target);
        let next = menu_item(mtm, "Next Track", 2, &target);
        let previous = menu_item(mtm, "Previous Track", 3, &target);
        menu.addItem(&play_pause);
        menu.addItem(&next);
        menu.addItem(&previous);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&menu_item(mtm, "Show Playhead", 4, &target));
        menu.addItem(&menu_item(mtm, "Mini Player", 5, &target));
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&menu_item(mtm, "Quit Playhead", 6, &target));
        *target.ivars().menu.borrow_mut() = Some(menu);
        *target.ivars().item.borrow_mut() = Some(item.clone());

        Some((
            Self {
                item,
                target,
                play_pause,
                next,
                previous,
                last: RefCell::new(None),
            },
            rx,
        ))
    }

    pub fn update(&self, state: &super::MenuBarState) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let mut last = self.last.borrow_mut();
        let prev = last.as_ref();
        if prev.is_none_or(|prev| prev.playing != state.playing) {
            self.play_pause
                .setTitle(&NSString::from_str(if state.playing {
                    "Pause"
                } else {
                    "Play"
                }));
        }
        if prev.is_none_or(|prev| prev.has_track != state.has_track) {
            for item in [&self.play_pause, &self.next, &self.previous] {
                item.setEnabled(state.has_track);
            }
        }
        if let Some(button) = self.item.button(mtm) {
            let tooltip = state.tooltip();
            if prev.is_none_or(|prev| prev.tooltip() != tooltip) {
                button.setToolTip(Some(&NSString::from_str(&tooltip)));
            }
            if prev.is_none_or(|prev| prev.playing != state.playing) {
                // SAFETY: NSStatusBarButton's own property: the icon greys out while nothing plays.
                unsafe {
                    let _: () = msg_send![&*button, setAppearsDisabled: !state.playing];
                }
            }
        }
        *last = Some(state.clone());
    }
}

impl Drop for StatusItem {
    fn drop(&mut self) {
        *self.target.ivars().item.borrow_mut() = None;
        if MainThreadMarker::new().is_some() {
            NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
        }
    }
}
