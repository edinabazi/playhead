//! What a `MenuView` does with the pointer and keys (`use-proximity-hover.ts` and the
//! `Dropdown`'s key handling), opening submenus on hover and choosing items.

use gpui_kit::{App, AppContext, Context, Pixels, Point, Window};
use playhead_model::menu_position::submenu_opens_left;
use playhead_model::proximity;

use super::view::{MenuView, OpenSubmenu};
use crate::widgets::motion::{self, now};

/// The renderer sizes the side check for a `w-52` submenu.
const SUBMENU_WIDTH: f32 = 208.0;

impl MenuView {
    /// The item under the pointer, or the nearest one between items.
    pub(super) fn pointer_moved(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let index = {
            let layout = self.layout.borrow();
            let y = f32::from(position.y - layout.origin.y);
            let spans: Vec<_> = layout
                .rects
                .iter()
                .map(|rect| Some((rect.top as f32, rect.height as f32)))
                .collect();
            proximity::nearest(&spans, y)
        };
        if let Some(index) = index {
            self.set_active(index, cx);
        }
    }

    pub(super) fn set_active(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.active == Some(index) && self.highlight.is_shown() {
            return;
        }
        let Some(rect) = self.layout.borrow().rects.get(index).copied() else {
            return;
        };
        self.active = Some(index);
        if motion::reduced(cx) {
            self.highlight.snap(rect);
        } else {
            self.highlight.show(rect, now());
        }
        cx.notify();
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        self.active = None;
        if motion::reduced(cx) {
            self.highlight.clear();
        } else {
            self.highlight.hide(now());
        }
        cx.notify();
    }

    fn submenu_hovered(&self, cx: &App) -> bool {
        self.submenu
            .as_ref()
            .is_some_and(|open| open.trigger_hovered || open.view.read(cx).wrapper_hovered)
    }

    /// The pointer left the panel. A submenu is part of the menu in the renderer's DOM, so
    /// moving into one keeps the trigger lit.
    pub(super) fn panel_hover(
        &mut self,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.panel_hovered = hovered;
        if !hovered {
            cx.defer_in(window, |this, _, cx| this.settle(cx));
        }
    }

    /// Closes a submenu nothing hovers and drops the highlight once the pointer is off both.
    pub(super) fn settle(&mut self, cx: &mut Context<Self>) {
        if self.submenu.is_some() && !self.submenu_hovered(cx) {
            self.submenu = None;
            cx.notify();
        }
        if !self.panel_hovered && self.submenu.is_none() && self.active.is_some() {
            self.leave(cx);
        }
    }

    pub(super) fn wrapper_hover(
        &mut self,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wrapper_hovered = hovered;
        if let Some(parent) = self.parent.as_ref().and_then(|parent| parent.upgrade()) {
            window.defer(cx, move |_, cx| {
                parent.update(cx, |parent, cx| parent.settle(cx))
            });
        }
    }

    /// The trigger row's `onMouseEnter` / `onMouseLeave`.
    pub(super) fn trigger_hovered(
        &mut self,
        index: usize,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &mut self.submenu {
            Some(open) if open.index == index => open.trigger_hovered = hovered,
            _ if hovered => self.open_submenu(index, window, cx),
            _ => {}
        }
        if !hovered {
            cx.defer_in(window, |this, _, cx| this.settle(cx));
        }
    }

    fn open_submenu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let spec = (self.build)(cx);
        let Some(submenu) = spec.nth_item(index).and_then(|item| item.submenu.clone()) else {
            return;
        };
        let opens_left = {
            let layout = self.layout.borrow();
            layout.rects.get(index).is_some_and(|rect| {
                let left = f32::from(layout.origin.x) + rect.left as f32;
                let width = f32::from(window.viewport_size().width);
                submenu_opens_left(left, left + rect.width as f32, SUBMENU_WIDTH, width)
            })
        };
        let parent = cx.entity().downgrade();
        let view = cx.new(|cx| MenuView::submenu(submenu.build, parent, cx));
        self.submenu = Some(OpenSubmenu {
            index,
            view,
            opens_left,
            trigger_hovered: true,
        });
        cx.notify();
    }

    pub(super) fn opens_left(&self, cx: &App) -> bool {
        self.parent
            .as_ref()
            .and_then(|parent| parent.upgrade())
            .and_then(|parent| parent.read(cx).submenu.as_ref().map(|open| open.opens_left))
            .unwrap_or(false)
    }

    /// Arrows: down and right forward, up and left back, wrapping.
    pub(super) fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.layout.borrow().rects.len() as isize;
        if count == 0 {
            return;
        }
        let next = match self.active {
            Some(index) => (index as isize + by).rem_euclid(count),
            None if by > 0 => 0,
            None => count - 1,
        };
        self.set_active(next as usize, cx);
    }

    pub(super) fn jump(&mut self, to_end: bool, cx: &mut Context<Self>) {
        let count = self.layout.borrow().rects.len();
        if count > 0 {
            self.set_active(if to_end { count - 1 } else { 0 }, cx);
        }
    }

    /// Chooses an item: a submenu trigger toggles its submenu, anything else runs and closes
    /// the menu unless it stays open (the column checkboxes).
    pub(super) fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let spec = (self.build)(cx);
        let Some(item) = spec.nth_item(index).cloned() else {
            return;
        };
        if item.disabled {
            return;
        }
        if item.submenu.is_some() {
            if self
                .submenu
                .as_ref()
                .is_some_and(|open| open.index == index)
            {
                self.submenu = None;
                cx.notify();
            } else {
                self.open_submenu(index, window, cx);
            }
            return;
        }
        let keep_open = item.keep_open;
        let on_select = item.on_select;
        window.defer(cx, move |window, cx| {
            if !keep_open {
                super::close(window, cx);
            }
            if let Some(on_select) = on_select {
                on_select(window, cx);
            }
        });
        cx.notify();
    }
}
