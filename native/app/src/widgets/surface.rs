//! The design system's raised surfaces, so every overlay is drawn the same way. `popover` is
//! near-opaque glass for small things that hang off a control (menus, toasts); `panel` is the
//! same tone, solid, for a large one whose controls would show what lies under 4 % glass (the
//! Sound panel); `sheet` is solid `ground` for dialogs that take over the window.

use gpui_kit::{px, BoxShadow, Styled};

use crate::theme;

/// The overlay shadow every raised surface casts.
pub fn overlay_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow::new(
        px(0.0),
        px(theme::SHADOW_OVERLAY_Y),
        theme::shadow_overlay(),
    )
    .blur_radius(px(theme::SHADOW_OVERLAY_BLUR))]
}

/// The smaller shadow under things that float over the content (the drag pill, a marker's
/// bubble).
pub fn floating_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow::new(
        px(0.0),
        px(theme::SHADOW_FLOATING_Y),
        theme::shadow_floating(),
    )
    .blur_radius(px(theme::SHADOW_FLOATING_BLUR))]
}

/// The ring and shadow both surfaces share, over `background`.
fn raised<E: Styled>(element: E, background: gpui_kit::Hsla) -> E {
    element
        .rounded(px(theme::RADIUS_LG))
        .border_1()
        .border_color(theme::hairline())
        .bg(background)
        .shadow(overlay_shadow())
        .text_color(theme::ink())
}

/// Glass at 96 %: menus, toasts.
pub fn popover<E: Styled>(element: E) -> E {
    raised(element, theme::glass())
}

/// Solid `card`: a large popover.
pub fn panel<E: Styled>(element: E) -> E {
    raised(element, theme::card())
}

/// Solid `ground`: dialogs.
pub fn sheet<E: Styled>(element: E) -> E {
    raised(element, theme::ground())
}
