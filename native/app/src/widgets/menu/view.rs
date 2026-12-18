//! A menu on screen (`Dropdown`): the panel, the hover highlight under the items, per-item tints
//! and checks, and an open submenu. The items are rebuilt from the owner's closure each render.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{
    anchored, deferred, div, point, prelude::*, px, Anchor, AnyElement, Context, Entity,
    FocusHandle, IntoElement, ParentElement, Pixels, Point, Styled, WeakEntity, Window,
};
use playhead_model::menu_position::{clamp_menu_point, column_menu, Align};
use playhead_model::motion::{Animated, CubicBezier, Highlight, Rect, Transition};

use super::entry::{Build, MenuEntry, MenuMotion, MenuSpec, LABEL_HEIGHT};
use super::host::Placement;
use super::item::{self, Look};
use super::presence::Presence;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::motion::{self, now};

/// A shortcut beside an item's label, and how close a menu may come to the window's edge.
const DETAIL_TEXT: f32 = 10.0;
const WINDOW_MARGIN: f32 = 8.0;

/// Where the items were last painted: the panel's padding-box origin in the window, and each
/// item's rect inside it (the coordinates the highlight is placed in).
#[derive(Default)]
pub(super) struct Layout {
    pub origin: Point<Pixels>,
    pub size: (f32, f32),
    pub rects: Vec<Rect>,
}

pub(super) struct Origin {
    pub x: f32,
    pub y: f32,
    pub above: bool,
    pub max_height: Option<f32>,
}

pub(super) struct OpenSubmenu {
    pub index: usize,
    pub view: Entity<MenuView>,
    pub opens_left: bool,
    pub trigger_hovered: bool,
}

pub struct MenuView {
    pub(super) build: Build,
    pub(super) placement: Option<Placement>,
    pub(super) parent: Option<WeakEntity<MenuView>>,
    pub(super) motion: MenuMotion,
    pub(super) focus: FocusHandle,
    pub(super) active: Option<usize>,
    pub(super) panel_hovered: bool,
    pub(super) wrapper_hovered: bool,
    pub(super) highlight: Highlight,
    tints: Vec<Animated>,
    checks: Vec<(bool, Option<Animated>)>,
    mounted: bool,
    pub(super) layout: Rc<RefCell<Layout>>,
    pub(super) submenu: Option<OpenSubmenu>,
    pub(super) presence: Option<Presence>,
}

/// `transition-[color] duration-80` with CSS's default ease.
fn tint() -> Transition {
    Transition::tween(0.08, CubicBezier::CSS_EASE)
}

impl MenuView {
    fn new(build: Build, motion: MenuMotion, cx: &mut Context<Self>) -> Self {
        Self {
            build,
            placement: None,
            parent: None,
            motion,
            focus: cx.focus_handle(),
            active: None,
            panel_hovered: false,
            wrapper_hovered: false,
            highlight: Highlight::default(),
            tints: Vec::new(),
            checks: Vec::new(),
            mounted: false,
            layout: Rc::default(),
            submenu: None,
            presence: None,
        }
    }

    pub(super) fn root(
        build: Build,
        placement: Placement,
        motion: MenuMotion,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            placement: Some(placement),
            ..Self::new(build, motion, cx)
        }
    }

    pub(super) fn submenu(
        build: Build,
        parent: WeakEntity<MenuView>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            parent: Some(parent),
            ..Self::new(build, MenuMotion::None, cx)
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Starts the exit; `false` when the menu has none and is gone at once.
    pub(super) fn start_exit(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        if motion::reduced(cx) {
            return false;
        }
        let motion = self.motion;
        self.presence
            .get_or_insert_with(|| Presence::enter(MenuMotion::None, false, now()))
            .exit(motion, now())
    }

    /// Brings tints and checks in line with the items: lit when active or checked, checks drawn
    /// in (but not on the first frame) and out.
    pub(super) fn sync(&mut self, spec: &MenuSpec, now: f64, reduced: bool) {
        let count = spec.item_count();
        for index in 0..count {
            let Some(item) = spec.nth_item(index) else {
                break;
            };
            let lit = if self.active == Some(index) || item.checked {
                1.0
            } else {
                0.0
            };
            match self.tints.get_mut(index) {
                Some(tint) if reduced => tint.set(lit),
                Some(tint) => tint.animate_to(lit, now),
                None => self.tints.push(Animated::new(lit, tint())),
            }
            let drawn = (!self.mounted && item.checked)
                .then(|| Animated::new(1.0, Transition::duration(0.0)));
            match self.checks.get_mut(index) {
                Some((was, check)) if *was != item.checked => {
                    *was = item.checked;
                    if reduced {
                        *check = item
                            .checked
                            .then(|| Animated::new(1.0, Transition::duration(0.0)));
                    } else if item.checked {
                        let ease = Transition::tween(0.08, CubicBezier::EASE_OUT);
                        *check = Some(Animated::enter(0.0, 1.0, now, ease));
                    } else if let Some(check) = check {
                        let ease = Transition::tween(0.04, CubicBezier::EASE_IN);
                        check.animate_with(0.0, now, ease);
                    }
                }
                Some(_) => {}
                None => self.checks.push((item.checked, drawn)),
            }
        }
        self.tints.truncate(count);
        self.checks.truncate(count);
        self.mounted = true;
    }

    pub(super) fn look(&self, index: usize, now: f64) -> Look {
        Look {
            lit: self.tints.get(index).map_or(0.0, |tint| tint.value(now)) as f32,
            check: self
                .checks
                .get(index)
                .and_then(|(_, check)| check.as_ref())
                .map_or(0.0, |check| check.value(now)) as f32,
        }
    }

    pub(super) fn is_animating(&self, now: f64) -> bool {
        self.highlight.is_animating(now)
            || self.tints.iter().any(|tint| !tint.is_done(now))
            || self
                .checks
                .iter()
                .any(|(_, check)| check.as_ref().is_some_and(|check| !check.is_done(now)))
            || self
                .presence
                .as_ref()
                .is_some_and(|presence| !presence.is_done(now))
    }

    /// The root menu's top-left (`clampMenuPoint` with the menu's real size), whether it
    /// opened above its point, and the height it may take.
    pub(super) fn origin(&self, spec: &MenuSpec, window: &Window) -> Option<Origin> {
        let viewport = window.viewport_size();
        let window_size = (f32::from(viewport.width), f32::from(viewport.height));
        let size = (spec.width, spec.height());
        let (point, align) = match self.placement? {
            Placement::Pointer(at) => ((f32::from(at.x), f32::from(at.y)), Align::Left),
            Placement::Below {
                trigger,
                align,
                gap,
            } => {
                let x = match align {
                    Align::Left => trigger.left(),
                    Align::Right => trigger.right(),
                };
                ((f32::from(x), f32::from(trigger.bottom()) + gap), align)
            }
            Placement::Columns { trigger } => {
                let edges = (
                    f32::from(trigger.right()),
                    f32::from(trigger.top()),
                    f32::from(trigger.bottom()),
                );
                let (x, y, above, max_height) = column_menu(edges, size.1, window_size);
                return Some(Origin {
                    x,
                    y,
                    above,
                    max_height: Some(max_height),
                });
            }
        };
        let (x, y) = clamp_menu_point(point, align, size, window_size);
        Some(Origin {
            x,
            y,
            above: y < point.1,
            max_height: None,
        })
    }

    pub(super) fn entry(
        &mut self,
        entry: &MenuEntry,
        index: &mut usize,
        now: f64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match entry {
            MenuEntry::Separator => div()
                .flex_none()
                .my(px(theme::SPACE_2))
                .mx(px(-super::entry::PADDING))
                .border_t_1()
                .border_color(theme::hairline())
                .into_any_element(),
            MenuEntry::Label { text, detail } => div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .h(px(LABEL_HEIGHT))
                .px(px(theme::SPACE_3))
                .text_style(TextStyle::Caption)
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(theme::muted())
                .child(text.clone())
                .children(detail.clone().map(|detail| {
                    div()
                        .font_family(theme::mono_family())
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_size(px(DETAIL_TEXT))
                        .text_color(theme::muted())
                        .child(detail)
                }))
                .into_any_element(),
            MenuEntry::Item(menu_item) => {
                let at = *index;
                *index += 1;
                let row = item::render(menu_item, at, self.look(at, now))
                    .on_click(cx.listener(move |this, _, window, cx| this.select(at, window, cx)));
                if menu_item.submenu.is_none() {
                    return row.into_any_element();
                }
                let submenu = self.submenu_element(at);
                div()
                    .id(("submenu-trigger", at))
                    .relative()
                    .flex_none()
                    .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                        this.trigger_hovered(at, *hovered, window, cx)
                    }))
                    .child(row)
                    .children(submenu)
                    .into_any_element()
            }
        }
    }

    /// The open submenu beside its trigger: `top-[-5px]`, `left-[calc(100%-2px)] pl-2` (or the
    /// mirror on the left).
    fn submenu_element(&self, index: usize) -> Option<AnyElement> {
        let open = self.submenu.as_ref().filter(|open| open.index == index)?;
        let layout = self.layout.borrow();
        let rect = layout.rects.get(index)?;
        let left = f32::from(layout.origin.x) + rect.left as f32;
        let top = f32::from(layout.origin.y) + rect.top as f32 - 5.0;
        let (anchor, x) = if open.opens_left {
            (Anchor::TopRight, left + 2.0)
        } else {
            (Anchor::TopLeft, left + rect.width as f32 - 2.0)
        };
        Some(
            deferred(
                anchored()
                    .anchor(anchor)
                    .position(point(px(x), px(top)))
                    .snap_to_window_with_margin(px(WINDOW_MARGIN))
                    .child(open.view.clone()),
            )
            .with_priority(11)
            .into_any_element(),
        )
    }
}
