//! Drawing a `MenuView`: the panel (`rounded-xl border p-1 gap-0.5` with its shadow), the hover
//! fills under the items, and where it sits: the root at its clamped point, a submenu inside the
//! 8 px bridge that keeps it open while the pointer crosses.

use gpui_kit::{
    anchored, deferred, div, point, prelude::*, px, Bounds, BoxShadow, Context, IntoElement,
    MouseDownEvent, MouseMoveEvent, ParentElement, Render, Styled, Window,
};

use super::entry::MenuSpec;
use super::view::MenuView;
use super::{Confirm, Dismiss, SelectFirst, SelectLast, SelectNext, SelectPrevious, CONTEXT};
use crate::theme;
use crate::widgets::motion::now;
use crate::window::no_drag;
use playhead_model::motion::Rect;

impl MenuView {
    fn panel(
        &mut self,
        spec: &MenuSpec,
        now: f64,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let frames = self.highlight.frames(now);
        let skip = 1 + frames.len();
        let kinds: Vec<bool> = spec
            .entries
            .iter()
            .map(|entry| matches!(entry, super::MenuEntry::Item(_)))
            .collect();
        let layout = self.layout.clone();
        let mut index = 0;
        let entries: Vec<_> = spec
            .entries
            .iter()
            .map(|entry| self.entry(entry, &mut index, now, cx))
            .collect();
        let (shadow_y, blur, alpha) = spec.shadow;
        no_drag(div())
            .on_children_prepainted(move |bounds, _, _| {
                let Some(probe) = bounds.first() else { return };
                let mut layout = layout.borrow_mut();
                layout.origin = probe.origin;
                layout.size = (f32::from(probe.size.width), f32::from(probe.size.height));
                layout.rects = bounds
                    .iter()
                    .skip(skip)
                    .zip(&kinds)
                    .filter(|(_, item)| **item)
                    .map(|(bounds, _)| Rect {
                        left: f64::from(f32::from(bounds.origin.x - probe.origin.x)),
                        top: f64::from(f32::from(bounds.origin.y - probe.origin.y)),
                        width: f64::from(f32::from(bounds.size.width)),
                        height: f64::from(f32::from(bounds.size.height)),
                    })
                    .collect();
            })
            .id("menu-panel")
            .relative()
            .flex()
            .flex_col()
            .gap(px(super::entry::GAP))
            .w(px(spec.width))
            .p(px(super::entry::PADDING))
            .rounded(px(12.0))
            .border_1()
            .border_color(theme::menu_border())
            .bg(spec.background)
            .shadow(vec![BoxShadow {
                color: theme::black(alpha),
                offset: point(px(0.0), px(shadow_y)),
                blur_radius: px(blur),
                spread_radius: px(0.0),
                inset: false,
            }])
            .text_color(theme::foreground())
            .font_family(theme::sans_family())
            // A submenu's wrapper blocks the mouse for it; blocking here too would hide the
            // pointer from the wrapper's hover.
            .when(self.parent.is_none(), |panel| panel.occlude())
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.pointer_moved(event.position, cx)
            }))
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                this.panel_hover(*hovered, window, cx)
            }))
            // The padding box, which item rects are measured from.
            .child(div().absolute().top_0().left_0().size_full())
            .children(frames.into_iter().map(|(rect, opacity)| {
                div()
                    .absolute()
                    .left(px(rect.left as f32))
                    .top(px(rect.top as f32))
                    .w(px(rect.width as f32))
                    .h(px(rect.height as f32))
                    .rounded(px(8.0))
                    .bg(theme::menu_hover())
                    .opacity(opacity as f32)
            }))
            .children(entries)
    }

    /// Whether `position` is on this menu's open submenu, bridge included.
    pub(super) fn submenu_contains(
        &self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        cx: &gpui_kit::App,
    ) -> bool {
        let Some(open) = &self.submenu else {
            return false;
        };
        let view = open.view.read(cx);
        let layout = view.layout.borrow();
        let (width, height) = layout.size;
        let bridge = 9.0;
        let left = f32::from(layout.origin.x) - if open.opens_left { 1.0 } else { bridge };
        let bounds = Bounds::new(
            point(px(left), layout.origin.y - px(1.0)),
            gpui_kit::size(px(width + 1.0 + bridge), px(height + 2.0)),
        );
        bounds.contains(&position) || view.submenu_contains(position, cx)
    }
}

impl Render for MenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now();
        let spec = (self.build)(cx);
        self.sync(&spec, now);
        let origin = self.origin(&spec, window);
        if self.presence.is_none() {
            let above = origin.as_ref().is_some_and(|origin| origin.above);
            self.presence = Some(super::presence::Presence::enter(self.motion, above, now));
        }
        let (y, opacity, exited) = self
            .presence
            .as_ref()
            .map_or((0.0, 1.0, false), |presence| {
                (
                    presence.y(now),
                    presence.opacity(now),
                    presence.is_exiting() && presence.is_done(now),
                )
            });
        if exited {
            let view = cx.entity();
            cx.defer(move |cx| {
                if let Some(host) = super::host(cx) {
                    host.update(cx, |host, cx| host.exited(&view, cx));
                }
            });
        }
        if self.is_animating(now) {
            window.request_animation_frame();
        }
        let max_height = origin.as_ref().and_then(|origin| origin.max_height);
        let panel = self
            .panel(&spec, now, cx)
            .opacity(opacity)
            .when_some(max_height, |panel, height| {
                panel.max_h(px(height)).overflow_y_scroll()
            });
        let Some(super::view::Origin { x, y: top, .. }) = origin else {
            // A submenu: the bridge (`pl-2` or `pr-2`) belongs to it, as in the renderer.
            let opens_left = self.opens_left(cx);
            return div()
                .id("submenu")
                .occlude()
                .when(opens_left, |wrapper| wrapper.pr(px(8.0)))
                .when(!opens_left, |wrapper| wrapper.pl(px(8.0)))
                .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                    this.wrapper_hover(*hovered, window, cx)
                }))
                .child(panel)
                .into_any_element();
        };
        let trigger = self.placement.and_then(|placement| placement.trigger());
        let panel = panel
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.jump(false, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| this.jump(true, cx)))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if let Some(index) = this.active {
                    this.select(index, window, cx);
                }
            }))
            .on_action(cx.listener(|_, _: &Dismiss, window, cx| {
                window.defer(cx, super::close);
            }))
            .on_mouse_down_out(
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let on_trigger =
                        trigger.is_some_and(|trigger| trigger.contains(&event.position));
                    if on_trigger || this.submenu_contains(event.position, cx) {
                        return;
                    }
                    window.defer(cx, super::close);
                }),
            );
        deferred(anchored().position(point(px(x), px(top + y))).child(panel))
            // Over dialogs (2) and toasts (3), as the renderer's `z-[10000]`.
            .with_priority(10)
            .into_any_element()
    }
}
