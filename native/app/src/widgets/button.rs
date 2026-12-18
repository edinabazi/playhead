//! Buttons with words, from the design system: one filled Primary per screen, a ringed
//! Secondary for every other action, a plain Ghost for the quiet way out and a Danger word.

use gpui_kit::{
    div, prelude::*, px, App, ClickEvent, ElementId, FontWeight, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window,
};

use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::window::no_drag;

const DISABLED_OPACITY: f32 = 0.4;
/// A filled button eases off on hover.
const PRIMARY_HOVER_OPACITY: f32 = 0.9;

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

/// Every button's side padding but Primary's. A Ghost button that should line up with text
/// above it pulls back by this much.
pub const PADDING: f32 = theme::SPACE_6 - theme::SPACE_2 / 2.0;

impl RenderOnce for Button {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let height = match self.size {
            ButtonSize::Small => 28.0,
            ButtonSize::Medium => 32.0,
            ButtonSize::Large => 36.0,
        };
        let padding = if self.variant == ButtonVariant::Primary {
            theme::SPACE_7 - theme::SPACE_1
        } else {
            PADDING
        };
        // The design system's four: one filled Primary, a ringed Secondary (Tertiary is the
        // same), a plain muted Ghost and a Danger word, never a red fill.
        let (color, hover_color) = match self.variant {
            ButtonVariant::Primary => (theme::on_ink(), theme::on_ink()),
            ButtonVariant::Secondary | ButtonVariant::Tertiary => (theme::ink(), theme::ink()),
            ButtonVariant::Ghost => (theme::muted(), theme::ink()),
            ButtonVariant::Danger => (theme::danger(), theme::danger()),
        };
        let ringed = matches!(
            self.variant,
            ButtonVariant::Secondary | ButtonVariant::Tertiary
        );
        let primary = self.variant == ButtonVariant::Primary;
        let button = no_drag(div().id(self.id))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(height))
            .px(px(padding))
            .rounded(px(theme::RADIUS_FULL))
            .text_style(TextStyle::Footnote)
            .font_weight(FontWeight::MEDIUM)
            .line_height(px(theme::LINE_CONTROL))
            .text_color(color)
            .when(primary, |button| button.bg(theme::ink()))
            .when(ringed, |button| {
                button.border_1().border_color(theme::hairline())
            })
            .when_some(self.leading, |button, name| {
                button
                    .gap(px(theme::SPACE_3 - theme::SPACE_1))
                    .child(icon(name, 12.0, color))
            })
            .child(self.label);
        if self.disabled {
            return button.opacity(DISABLED_OPACITY);
        }
        button
            .hover(move |style| {
                if primary {
                    style.opacity(PRIMARY_HOVER_OPACITY)
                } else if ringed {
                    // Firm the ring rather than fill it: a fill reads as pressed or chosen.
                    style.border_color(theme::line_strong())
                } else {
                    style.bg(theme::hover_tint()).text_color(hover_color)
                }
            })
            .when_some(self.on_click, |button, handler| button.on_click(handler))
    }
}
