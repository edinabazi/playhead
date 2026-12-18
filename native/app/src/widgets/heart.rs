//! `FavoriteHeartButton.tsx`, in the player and in track rows: a 28 px heart that pops, bursts a
//! ring and throws sparks when a track is loved (`playhead_model::motion::heart`). A heart that
//! appears already loved, like a row scrolling into view, stays still.

use gpui_kit::{
    div, prelude::*, px, App, BoxShadow, ClickEvent, ElementId, IntoElement, ParentElement,
    RenderOnce, Styled, Window,
};
use playhead_model::motion::heart::heart;

use super::icon::{icon, Icon};
use super::motion;
use super::tooltip::{self, Side};
use crate::theme;
use crate::window::no_drag;

const SIZE: f32 = 28.0;
const ICON: f32 = 18.0;
/// The room around the glyph inside the button: how far a heart at a row's end reaches past
/// the column so its glyph sits on the column's edge.
pub const BLEED: f32 = (SIZE - ICON) / 2.0;
const DISABLED_OPACITY: f32 = 0.4;
const TOOLTIP_GAP: f32 = 8.0;
/// The burst: an ink ring, and sparks with a soft ink glow.
const RING_ALPHA: f32 = 0.7;
const GLOW_ALPHA: f32 = 0.48;
const GLOW_BLUR: f32 = 8.0;

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

struct HeartState {
    loved: bool,
    changed_at: Option<f64>,
}

#[derive(IntoElement)]
pub struct FavoriteHeart {
    id: ElementId,
    loved: bool,
    disabled: bool,
    in_list: bool,
    tooltip_side: Side,
    on_click: Option<Handler>,
}

impl FavoriteHeart {
    pub fn new(id: impl Into<ElementId>, loved: bool) -> Self {
        Self {
            id: id.into(),
            loved,
            disabled: false,
            in_list: false,
            tooltip_side: Side::Top,
            on_click: None,
        }
    }

    /// Marks this heart as living inside a cached track row so macOS uses a zero-redraw
    /// Core Animation hover pill instead of invalidating `TrackList` on pointer sweep.
    pub fn in_list(mut self) -> Self {
        self.in_list = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Rows show the tooltip above (the default), the player below.
    pub fn tooltip_side(mut self, side: Side) -> Self {
        self.tooltip_side = side;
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

impl RenderOnce for FavoriteHeart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let loved = self.loved;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| HeartState {
            loved,
            changed_at: None,
        });
        let now = motion::now();
        let changed_at = state.update(cx, |state, _| {
            if state.loved != loved {
                state.loved = loved;
                state.changed_at = Some(now);
            }
            state.changed_at
        });
        let frame = heart(loved, changed_at.map(|at| now - at), motion::reduced(cx));
        if frame.animating {
            window.request_animation_frame();
        }
        let color = if loved { theme::brand() } else { theme::muted() };
        let label = if loved {
            "Remove from Loved"
        } else {
            "Add to Loved"
        };
        let center = SIZE / 2.0;
        let ring = frame.ring.map(|(scale, opacity)| {
            let size = SIZE * scale;
            div()
                .absolute()
                .left(px(center - size / 2.0))
                .top(px(center - size / 2.0))
                .size(px(size))
                .rounded_full()
                .border_1()
                .border_color(theme::alpha(theme::brand(), RING_ALPHA))
                .opacity(opacity)
        });
        let sparks = frame.sparks.iter().map(|spark| {
            let glow = theme::alpha(theme::brand(), GLOW_ALPHA);
            div()
                .absolute()
                .left(px(center + spark.x - spark.size / 2.0))
                .top(px(center + spark.y - spark.size / 2.0))
                .size(px(spark.size))
                .rounded_full()
                .bg(theme::brand())
                .opacity(spark.opacity)
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), glow).blur_radius(px(GLOW_BLUR))
                ])
        });
        let icon_size = ICON * frame.icon_scale;
        let use_native_hover = self.in_list && crate::window::native_layers::SUPPORTED;
        let heart_group = gpui_kit::SharedString::from(format!("favorite-heart-{:?}", self.id));
        let mut button = no_drag(div().id(self.id))
            .relative()
            .flex()
            .flex_none()
            .size(px(SIZE))
            .rounded_full()
            .items_center()
            .justify_center()
            .when(self.disabled, |button| button.opacity(DISABLED_OPACITY))
            .when(!self.disabled && use_native_hover, |button| {
                crate::window::native_layers::control_hover(
                    button,
                    crate::window::native_layers::HoverScope::TrackList,
                    theme::RADIUS_FULL,
                )
            })
            .when(!self.disabled && !use_native_hover && !loved, |button| {
                button.group(heart_group.clone())
            })
            .children(ring)
            .child(
                div()
                    .flex()
                    .size(px(ICON))
                    .items_center()
                    .justify_center()
                    .child(
                        icon(
                            if loved {
                                Icon::HeartFilled
                            } else {
                                Icon::Heart
                            },
                            icon_size,
                            color,
                        )
                        .when(!self.disabled && !use_native_hover && !loved, |icon| {
                            icon.group_hover(heart_group, |style| style.text_color(theme::ink()))
                        }),
                    ),
            )
            .children(sparks);
        button = if self.in_list {
            tooltip::tooltip_with_delay(
                button,
                label,
                (self.tooltip_side, TOOLTIP_GAP),
                false,
                std::time::Duration::from_millis(550),
                window,
                cx,
            )
        } else {
            tooltip::tooltip(
                button,
                label,
                (self.tooltip_side, TOOLTIP_GAP),
                false,
                window,
                cx,
            )
        };
        if let Some(handler) = self.on_click.filter(|_| !self.disabled) {
            button = button.on_click(move |event, window, cx| {
                cx.stop_propagation();
                handler(event, window, cx);
            });
        }
        button
    }
}
