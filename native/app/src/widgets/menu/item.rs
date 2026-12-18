//! One `MenuItem` row: a 16 px icon, the footnote label and the check, lit (ink, bolder
//! strokes) while it is the active or checked item.

use gpui_kit::{
    div, prelude::*, px, FontWeight, Hsla, ParentElement, SharedString, Stateful, Styled,
};

use super::entry::{MenuItem, ITEM_HEIGHT};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::icon_stroke;
use crate::widgets::Icon;

/// An item's icon, and the stroke it takes while lit (it rests at `theme::ICON_STROKE`).
const ICON: f32 = 16.0;
const LIT_STROKE: f32 = 2.0;
/// The check drawn in on a chosen item; the 24-unit Lucide box it is drawn in.
const CHECK_STROKE: f32 = 2.0;
const LUCIDE_BOX: f32 = 24.0;
/// A submenu's chevron, inset from the item's right edge, and the room the item keeps for it.
const CHEVRON: f32 = 14.0;
const CHEVRON_INSET: f32 = 8.0;
const SUBMENU_ROOM: f32 = 32.0;
const DISABLED_OPACITY: f32 = 0.4;

/// How lit the row is (0 idle, 1 active or checked) and how much of the check is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub lit: f32,
    pub check: f32,
}

fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    Hsla {
        h: to.h,
        s: from.s + (to.s - from.s) * t,
        l: from.l + (to.l - from.l) * t,
        a: from.a + (to.a - from.a) * t,
    }
}

/// How far along x the check `M4 12L9 17L20 6` reaches when `progress` of its length is drawn.
/// The path only moves right, so drawing it is revealing it from the left.
fn check_reach(progress: f32) -> f32 {
    let first = (25.0f32 + 25.0).sqrt();
    let second = (121.0f32 + 121.0).sqrt();
    let drawn = progress.clamp(0.0, 1.0) * (first + second);
    if drawn <= first {
        4.0 + 5.0 * drawn / first
    } else {
        9.0 + 11.0 * (drawn - first) / second
    }
}

pub fn render(item: &MenuItem, index: usize, look: Look) -> Stateful<gpui_kit::Div> {
    let lit = look.lit.clamp(0.0, 1.0);
    // `transition-[color,stroke-width]`: the stroke can't ease, so it changes halfway.
    let stroke = if lit >= 0.5 {
        LIT_STROKE
    } else {
        theme::ICON_STROKE
    };
    let icon_color = mix(theme::muted(), theme::ink(), lit);
    let weight = if item.checked {
        FontWeight::MEDIUM
    } else {
        FontWeight::NORMAL
    };
    div()
        .id(SharedString::from(format!("menu-item-{index}")))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::SPACE_3))
        .h(px(ITEM_HEIGHT))
        .px(px(theme::SPACE_3))
        .rounded(px(theme::RADIUS_LG - super::entry::PADDING))
        .when(item.submenu.is_some(), |row| row.pr(px(SUBMENU_ROOM)))
        .when(item.disabled, |row| row.opacity(DISABLED_OPACITY))
        .children(
            item.icon
                .map(|icon| icon_stroke(icon, ICON, icon_color, stroke)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_style(TextStyle::Footnote)
                .font_weight(weight)
                .text_color(theme::ink())
                .child(item.label.clone()),
        )
        .when(look.check > 0.0, |row| {
            let width = ((check_reach(look.check) + 1.0) / LUCIDE_BOX * ICON).min(ICON);
            row.child(
                div()
                    .flex_none()
                    .w(px(width))
                    .h(px(ICON))
                    .overflow_hidden()
                    .child(icon_stroke(Icon::Check, ICON, theme::ink(), CHECK_STROKE)),
            )
        })
        .when(item.submenu.is_some(), |row| {
            row.child(
                div()
                    .absolute()
                    .right(px(CHEVRON_INSET))
                    .top(px((ITEM_HEIGHT - CHEVRON) / 2.0))
                    .child(icon_stroke(
                        Icon::ChevronRight,
                        CHEVRON,
                        theme::muted(),
                        theme::ICON_STROKE,
                    )),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::check_reach;

    #[test]
    fn the_check_draws_left_to_right() {
        assert_eq!(check_reach(0.0), 4.0);
        assert!((check_reach(1.0) - 20.0).abs() < 1e-4);
        assert!(check_reach(0.25) < 9.0 && check_reach(0.5) > 9.0);
    }
}
