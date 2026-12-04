//! Text buttons (`components/ui/button.tsx`): primary, secondary, tertiary, ghost and the red
//! destructive confirm the dialogs use.

use gpui_kit::{
    div, prelude::*, px, App, ClickEvent, ElementId, FontWeight, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window,
};

use crate::theme;
use crate::widgets::icon::{icon, Icon};
use crate::window::no_drag;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Tertiary,
    Ghost,
    Danger,
}

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonSize {
    Small,
    Medium,
    Large,
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    leading: Option<Icon>,
    on_click: Option<ClickHandler>,
}

#[allow(dead_code)]
impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            variant: ButtonVariant::Primary,
            size: ButtonSize::Medium,
            disabled: false,
            leading: None,
            on_click: None,
        }
    }

    /// An icon before the label (`leadingIcon`).
    pub fn leading(mut self, icon: Icon) -> Self {
        self.leading = Some(icon);
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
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

impl RenderOnce for Button {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (height, padding, text) = match self.size {
            ButtonSize::Small => (28.0, 12.0, 12.0),
            ButtonSize::Medium => (32.0, 16.0, 13.0),
            ButtonSize::Large => (36.0, 20.0, 14.0),
        };
        let clear = theme::white(0.0);
        let (background, hover, color, hover_color) = match self.variant {
            ButtonVariant::Primary => (
                theme::foreground(),
                theme::white(0.9),
                theme::black(1.0),
                theme::black(1.0),
            ),
            ButtonVariant::Secondary => (
                theme::white(0.1),
                theme::white(0.08),
                theme::foreground(),
                theme::foreground(),
            ),
            ButtonVariant::Tertiary => (
                clear,
                theme::white(0.08),
                theme::foreground(),
                theme::foreground(),
            ),
            ButtonVariant::Ghost => (
                clear,
                theme::white(0.08),
                theme::text_secondary(),
                theme::foreground(),
            ),
            ButtonVariant::Danger => (
                theme::danger(),
                theme::danger_hover(),
                theme::foreground(),
                theme::foreground(),
            ),
        };
        let button = no_drag(div().id(self.id))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(height))
            .px(px(padding))
            // `rounded-lg`: the default "rounded" shape in `shape-context.tsx`.
            .rounded(px(8.0))
            .text_size(px(text))
            .font_weight(FontWeight::MEDIUM)
            .bg(background)
            .text_color(color)
            .when(self.variant == ButtonVariant::Tertiary, |button| {
                button.border_1().border_color(theme::border())
            })
            .when_some(self.leading, |button, name| {
                button.gap(px(6.0)).child(icon(name, text + 2.0, color))
            })
            .child(self.label);
        if self.disabled {
            return button.opacity(0.5);
        }
        button
            .cursor_pointer()
            .hover(move |style| style.bg(hover).text_color(hover_color))
            .when_some(self.on_click, |button, handler| button.on_click(handler))
    }
}
