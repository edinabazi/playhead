//! The toast stack (`sonner.tsx` and `action-toasts.tsx`), bottom right, newest at the bottom.

use gpui_kit::{
    deferred, div, px, BoxShadow, Context, Entity, FontWeight, IntoElement, ParentElement, Render,
    Styled, Window,
};
use playhead_model::actions::Tone;

use crate::stores::toasts::{ToastItem, ToastKind, ToastStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::artwork::Artwork;
use crate::widgets::icon::{icon, Icon};

const MESSAGE_WIDTH: f32 = 356.0;
const THING_WIDTH: f32 = 320.0;
const TILE: f32 = 48.0;

pub struct Toasts {
    store: Entity<ToastStore>,
}

impl Toasts {
    pub fn new(store: Entity<ToastStore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store }
    }
}

/// Every toast: `glass`, a hairline edge and the overlay shadow, like the menus.
fn card(width: f32) -> gpui_kit::Div {
    div()
        .w(px(width))
        .rounded(px(theme::RADIUS_LG))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::glass())
        .shadow(vec![BoxShadow::new(
            px(0.0),
            px(theme::SHADOW_OVERLAY_Y),
            theme::shadow_overlay(),
        )
        .blur_radius(px(theme::SHADOW_OVERLAY_BLUR))])
        .text_color(theme::ink())
}

fn message(text: &str, tone: Tone) -> impl IntoElement {
    let symbol = match tone {
        Tone::Success => Icon::CircleCheck,
        Tone::Info => Icon::Info,
        Tone::Error => Icon::OctagonX,
    };
    let tint = if tone == Tone::Error {
        theme::danger()
    } else {
        theme::ink()
    };
    card(MESSAGE_WIDTH)
        .flex()
        .items_center()
        .gap(px(theme::SPACE_3))
        .px(px(theme::SPACE_6))
        .py(px(theme::SPACE_5))
        .text_style(TextStyle::Footnote)
        .font_weight(FontWeight::MEDIUM)
        .child(div().flex_none().child(icon(symbol, 16.0, tint)))
        .child(div().flex_1().min_w_0().child(text.to_string()))
}

/// A toast about one thing: a 48 px tile, then what happened (a muted caption), its name and
/// one more line.
fn about(tile: impl IntoElement, action: &str, name: String, detail: String) -> impl IntoElement {
    let line = |text: String, style: TextStyle, color| {
        div()
            .truncate()
            .text_style(style)
            .text_color(color)
            .child(text)
    };
    card(THING_WIDTH)
        .flex()
        .items_center()
        .gap(px(theme::SPACE_5))
        .p(px(theme::SPACE_5))
        .child(tile)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(line(action.to_string(), TextStyle::Caption, theme::muted()))
                .child(line(name, TextStyle::BodyMedium, theme::ink()))
                .child(line(detail, TextStyle::Caption, theme::muted())),
        )
}

fn track(
    action: &str,
    track: &playhead_model::records::LibraryTrack,
    detail: Option<&str>,
) -> impl IntoElement {
    let detail = detail
        .map(str::to_string)
        .unwrap_or_else(|| track.display_artist().to_string());
    about(
        Artwork::sized(track, TILE, theme::RADIUS_SM, 20.0),
        action,
        track.display_title().to_string(),
        detail,
    )
}

/// `showFolderActionToast`: the folder's initial on a tile, then its name and track count.
fn folder(name: &str, tracks: usize) -> impl IntoElement {
    let initial = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let count = format!(
        "{tracks} {} scanned",
        if tracks == 1 { "track" } else { "tracks" }
    );
    let tile = div()
        .flex_none()
        .size(px(TILE))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::wash())
        .flex()
        .items_center()
        .justify_center()
        .text_style(TextStyle::Callout)
        .text_color(theme::ink())
        .child(initial);
    about(tile, "Folder added", name.to_string(), count)
}

fn toast(item: &ToastItem) -> gpui_kit::AnyElement {
    match &item.kind {
        ToastKind::Message { text, tone } => message(text, *tone).into_any_element(),
        ToastKind::Track {
            action,
            track: t,
            detail,
        } => track(action, t, detail.as_deref()).into_any_element(),
        ToastKind::Folder { name, tracks } => folder(name, *tracks).into_any_element(),
    }
}

impl Render for Toasts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items: Vec<_> = self.store.read(cx).items().iter().map(toast).collect();
        if items.is_empty() {
            // Out of the shell's flex row, so it adds no gap beside the main column.
            return div().absolute().into_any_element();
        }
        deferred(
            div()
                .absolute()
                .right(px(34.0))
                .bottom(px(30.0))
                .flex()
                .flex_col()
                .items_end()
                .gap(px(theme::SPACE_3))
                .children(items),
        )
        .with_priority(3)
        .into_any_element()
    }
}
