//! Round icon buttons: the sidebar header's queue, search and settings buttons and the player's
//! smaller controls.

use gpui_kit::{
    div, prelude::*, px, App, ClickEvent, ElementId, Hsla, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use playhead_model::motion::buttons::IconMotion;

use super::icon::{icon, Icon};
use super::tooltip::{self, Side};
use crate::theme;
use crate::window::no_drag;

const ICON: f32 = 16.0;
const DISABLED_OPACITY: f32 = 0.4;
/// The sidebar header's tooltips sit above, this far off.
const TOOLTIP_GAP: f32 = 7.0;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct IconButton {
    pub(super) id: ElementId,
    pub(super) icon: Icon,
    pub(super) size: f32,
    pub(super) icon_size: f32,
    pub(super) active: bool,
    pub(super) color: Option<Hsla>,
    pub(super) tooltip: Option<SharedString>,
    tooltip_hides_on_click: bool,
    title: Option<SharedString>,
    plain: bool,
    halo: Option<IconMotion>,
    pub(super) disabled: bool,
    pub(super) on_click: Option<ClickHandler>,
}

#[allow(dead_code)]
impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: Icon) -> Self {
        Self {
            id: id.into(),
            icon,
            size: theme::ICON_BUTTON,
            icon_size: ICON,
            active: false,
            color: None,
            tooltip: None,
            tooltip_hides_on_click: false,
            title: None,
            plain: false,
            halo: None,
            disabled: false,
            on_click: None,
        }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// Shown pressed in the brand colour, like the queue button while the queue is open.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// No pill behind the icon: the player's buttons only change colour (`player/IconButton.tsx`).
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    /// The player's springy button with a halo (`player/IconButton.tsx`).
    pub fn halo(mut self, motion: IconMotion) -> Self {
        self.halo = Some(motion);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The dark pill (`tooltip.tsx`), for buttons the renderer wraps in `<Tooltip>`.
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// For buttons that open a dialog: the pill goes on click, as the renderer's does on blur.
    pub fn tooltip_hides_on_click(mut self) -> Self {
        self.tooltip_hides_on_click = true;
        self
    }

    /// A plain tooltip at the pointer, for buttons the renderer gives only a `title`.
    pub fn title(mut self, text: impl Into<SharedString>) -> Self {
        self.title = Some(text.into());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if let Some(motion) = self.halo {
            return super::halo_button::render(self, motion, window, cx);
        }
        let clear = theme::alpha(theme::ink(), 0.0);
        let (color, background, hover_background) = if self.active {
            (
                theme::brand(),
                theme::alpha(theme::brand(), 0.15),
                theme::alpha(theme::brand(), 0.20),
            )
        } else {
            (
                self.color.unwrap_or_else(theme::muted),
                clear,
                theme::hover_tint(),
            )
        };
        let (background, hover_background) = if self.plain {
            (clear, clear)
        } else {
            (background, hover_background)
        };
        let hover_color = if self.active {
            theme::brand()
        } else {
            theme::ink()
        };
        let mut button = no_drag(div().id(self.id))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.size))
            .rounded_full()
            .bg(background)
            .text_color(color)
            .hover(move |style| style.bg(hover_background))
            .group("icon-button")
            .when(self.disabled, |button| button.opacity(DISABLED_OPACITY))
            .child(
                icon(self.icon, self.icon_size, color)
                    .group_hover("icon-button", move |style| style.text_color(hover_color)),
            );
        if let Some(tooltip) = self.tooltip {
            button = tooltip::tooltip(
                button,
                tooltip,
                (Side::Top, TOOLTIP_GAP),
                self.tooltip_hides_on_click,
                window,
                cx,
            );
        } else if let Some(title) = self.title {
            button = button.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(title.clone()).build(window, cx)
            });
        }
        if let Some(handler) = self.on_click.filter(|_| !self.disabled) {
            button = button.on_click(move |event, window, cx| {
                cx.stop_propagation();
                handler(event, window, cx);
            });
        }
        button.into_any_element()
    }
}
