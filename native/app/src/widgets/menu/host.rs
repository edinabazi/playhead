//! The one open menu. Like the renderer's menus (portalled, one at a time), it is drawn over the
//! whole window by a host the app root holds, and owners open and close it by id.

use gpui_kit::{
    div, prelude::*, App, Bounds, Context, Entity, FocusHandle, Global, IntoElement, Pixels, Point,
    Render, SharedString, Styled, Window,
};
use playhead_model::menu_position::Align;

use super::entry::{MenuMotion, MenuSpec};
use super::view::MenuView;

#[derive(Clone, Copy, Debug)]
pub enum Placement {
    /// A right-click: the menu's corner at the pointer.
    Pointer(Point<Pixels>),
    /// Under a trigger, lined up with its `align` edge, `gap` below it. Presses on the trigger
    /// are left to the trigger, so clicking it again closes the menu.
    Below {
        trigger: Bounds<Pixels>,
        align: Align,
        gap: f32,
    },
    /// `getColumnMenuPosition`: under the trigger, or above it when cramped.
    Columns { trigger: Bounds<Pixels> },
}

impl Placement {
    /// The trigger, whose presses are its own.
    pub fn trigger(&self) -> Option<Bounds<Pixels>> {
        match *self {
            Placement::Pointer(_) => None,
            Placement::Below { trigger, .. } | Placement::Columns { trigger } => Some(trigger),
        }
    }
}

struct Open {
    owner: SharedString,
    view: Entity<MenuView>,
}

#[derive(Default)]
pub struct MenuHost {
    open: Option<Open>,
    /// Menus playing their exit.
    closing: Vec<Entity<MenuView>>,
    /// What had focus before the menu took it.
    restore: Option<FocusHandle>,
}

struct GlobalMenuHost(Entity<MenuHost>);

impl Global for GlobalMenuHost {}

pub fn install(cx: &mut App) {
    let host = cx.new(|_| MenuHost::default());
    cx.set_global(GlobalMenuHost(host));
}

/// The host, for the app root to draw.
pub fn host(cx: &App) -> Option<Entity<MenuHost>> {
    cx.try_global::<GlobalMenuHost>().map(|host| host.0.clone())
}

pub fn is_open(owner: &str, cx: &App) -> bool {
    host(cx).is_some_and(|host| {
        host.read(cx)
            .open
            .as_ref()
            .is_some_and(|open| open.owner == owner)
    })
}

/// True while any menu is open or playing its closing transition.
pub fn any_open(cx: &App) -> bool {
    host(cx).is_some_and(|host| {
        let host = host.read(cx);
        host.open.is_some() || !host.closing.is_empty()
    })
}

/// Opens `owner`'s menu, closing any other.
pub fn open(
    owner: impl Into<SharedString>,
    placement: Placement,
    motion: MenuMotion,
    build: impl Fn(&App) -> MenuSpec + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(host) = host(cx) else { return };
    close(window, cx);
    let restore = window.focused(cx);
    let view = cx.new(|cx| MenuView::root(std::rc::Rc::new(build), placement, motion, cx));
    let focus = view.read(cx).focus_handle();
    window.focus(&focus, cx);
    // A right-click opens the menu on mouse down; keep the shell from taking focus back as the
    // same press bubbles up to it.
    window.prevent_default();
    let owner = owner.into();
    host.update(cx, |host, cx| {
        host.open = Some(Open { owner, view });
        host.restore = restore;
        cx.notify();
    });
}

/// The trigger's click: opens the menu, or closes it when it is `owner`'s.
pub fn toggle(
    owner: impl Into<SharedString>,
    placement: Placement,
    motion: MenuMotion,
    build: impl Fn(&App) -> MenuSpec + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let owner = owner.into();
    if is_open(&owner, cx) {
        close(window, cx);
    } else {
        open(owner, placement, motion, build, window, cx);
    }
}

/// Closes the open menu, letting it play its exit.
pub fn close(window: &mut Window, cx: &mut App) {
    let Some(host) = host(cx) else { return };
    let (open, restore) = host.update(cx, |host, cx| {
        cx.notify();
        (host.open.take(), host.restore.take())
    });
    let Some(open) = open else { return };
    if let Some(focus) = restore {
        window.focus(&focus, cx);
    }
    let exits = open.view.update(cx, |view, cx| view.start_exit(cx));
    if exits {
        host.update(cx, |host, _| host.closing.push(open.view));
    }
}

impl MenuHost {
    /// A closing menu finished its exit.
    pub(super) fn exited(&mut self, view: &Entity<MenuView>, cx: &mut Context<Self>) {
        self.closing.retain(|closing| closing != view);
        cx.notify();
    }
}

impl Render for MenuHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Absolute, so it takes no room (or gap) in the root's row.
        div()
            .absolute()
            .top_0()
            .left_0()
            .children(self.closing.iter().cloned())
            .children(self.open.as_ref().map(|open| open.view.clone()))
    }
}
