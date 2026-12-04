//! One `MenuItem` row: a 16 px icon, the 13 px label and the check, lit (white, bolder strokes)
//! while it is the active or checked item.

use gpui_kit::{
    div, prelude::*, px, FontWeight, Hsla, ParentElement, SharedString, Stateful, Styled,
};

use super::entry::{MenuItem, ITEM_HEIGHT};
use crate::theme;
use crate::widgets::icon::icon_stroke;
use crate::widgets::Icon;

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
    let stroke = if lit >= 0.5 { 2.0 } else { 1.5 };
    let icon_color = mix(theme::text_secondary(), theme::foreground(), lit);
    let label_color = mix(theme::menu_item_foreground(), theme::foreground(), lit);
    let weight = if item.checked { 550.0 } else { 450.0 };
    div()
        .id(SharedString::from(format!("menu-item-{index}")))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .h(px(ITEM_HEIGHT))
        .px(px(8.0))
        .rounded(px(8.0))
        .when(item.submenu.is_some(), |row| row.pr(px(32.0)))
        .when(item.disabled, |row| row.opacity(0.4))
        .children(
            item.icon
                .map(|icon| icon_stroke(icon, 16.0, icon_color, stroke)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(theme::TEXT_SM))
                .line_height(px(19.5))
                .font_weight(FontWeight(weight))
                .text_color(label_color)
                .child(item.label.clone()),
        )
        .when(look.check > 0.0, |row| {
            let width = ((check_reach(look.check) + 1.0) / 24.0 * 16.0).min(16.0);
            row.child(
                div()
                    .flex_none()
                    .w(px(width))
                    .h(px(16.0))
                    .overflow_hidden()
                    .child(icon_stroke(Icon::Check, 16.0, theme::foreground(), 2.0)),
            )
        })
        .when(item.submenu.is_some(), |row| {
            row.child(
                div()
                    .absolute()
                    .right(px(8.0))
                    .top(px((ITEM_HEIGHT - 14.0) / 2.0))
                    .child(icon_stroke(
                        Icon::ChevronRight,
                        14.0,
                        theme::text_secondary(),
                        1.8,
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
