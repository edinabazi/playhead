//! The toast stack (`sonner.tsx` and `action-toasts.tsx`), bottom right, newest at the bottom.

use gpui_kit::{
    deferred, div, px, AnyElement, App, Context, ElementId, Entity, FontWeight, IntoElement,
    ParentElement, Render, Styled, Window,
};
use playhead_model::actions::Tone;

use crate::stores::toasts::{ToastItem, ToastKind, ToastStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::artwork::Artwork;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::motion::{self, Track};
use crate::widgets::surface;

/// The stack's corner: clear of the window's rounded corner and the page card's edge.
const STACK_RIGHT: f32 = 34.0;
const STACK_BOTTOM: f32 = 30.0;

const MESSAGE_WIDTH: f32 = 356.0;
const THING_WIDTH: f32 = 320.0;
const TILE: f32 = 48.0;

/// How far a toast rises into the stack on enter, and sinks as it fades out.
const ENTER_RISE: f32 = 16.0;
const EXIT_DROP: f32 = 8.0;

pub struct Toasts {
    store: Entity<ToastStore>,
}

impl Toasts {
    pub fn new(store: Entity<ToastStore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store }
    }
}

/// Every toast: the menus' glass `popover`.
fn card(width: f32) -> gpui_kit::Div {
    surface::popover(div().w(px(width)))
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

fn estimated_height(kind: &ToastKind) -> f32 {
    let border = 2.0;
    let padding = theme::SPACE_5 * 2.0;
    match kind {
        ToastKind::Message { .. } => TextStyle::Footnote.line_height() + padding + border,
        ToastKind::Track { .. } | ToastKind::Folder { .. } => {
            let text = TextStyle::Caption.line_height() * 2.0 + TextStyle::BodyMedium.line_height();
            text.max(TILE) + padding + border
        }
    }
}

fn toast(item: &ToastItem) -> AnyElement {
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

/// Brand toast motion:
/// - Enter: rises `ENTER_RISE` into place (and smoothly lifts older toasts above it) on
///   `theme::curves::settle()` (320 ms, no overshoot), while fading in on `theme::curves::quick()`
///   (140 ms).
/// - Exit: sinks `EXIT_DROP` and fades out on `theme::curves::quick()` (140 ms).
fn animated(item: &ToastItem, has_above: bool, cx: &App) -> AnyElement {
    let shift = estimated_height(&item.kind) + theme::SPACE_3;
    let body = div().relative().child(toast(item));
    #[cfg(target_os = "macos")]
    let body = body.child(crate::window::native_layers::waveform_cutout([0.0; 4]));
    if motion::reduced(cx) {
        return body.into_any_element();
    }
    if item.exiting {
        let tracks = vec![
            Track::movement(theme::curves::quick()),
            Track::fade(theme::curves::quick()),
        ];
        motion::together(
            body,
            ElementId::NamedInteger("toast-out".into(), item.id),
            tracks,
            cx,
            move |el, index, p| match index {
                0 => {
                    let el = el.top(px(EXIT_DROP * p));
                    if has_above {
                        el.mt(px(-shift * p))
                    } else {
                        el
                    }
                }
                _ => el.opacity((1.0 - p).clamp(0.0, 1.0)),
            },
        )
        .into_any_element()
    } else {
        let tracks = vec![
            Track::movement(theme::curves::settle()),
            Track::fade(theme::curves::quick()),
        ];
        motion::together(
            body,
            ElementId::NamedInteger("toast-in".into(), item.id),
            tracks,
            cx,
            move |el, index, p| match index {
                0 => {
                    let el = el.top(px(ENTER_RISE * (1.0 - p)));
                    if has_above {
                        el.mt(px(-shift * (1.0 - p)))
                    } else {
                        el
                    }
                }
                _ => el.opacity(p.clamp(0.0, 1.0)),
            },
        )
        .into_any_element()
    }
}

impl Render for Toasts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items: Vec<_> = self
            .store
            .read(cx)
            .items()
            .iter()
            .enumerate()
            .map(|(index, item)| animated(item, index > 0, cx))
            .collect();
        if items.is_empty() {
            // Out of the shell's flex row, so it adds no gap beside the main column.
            return div().absolute().into_any_element();
        }
        deferred(
            div()
                .absolute()
                .right(px(STACK_RIGHT))
                .bottom(px(STACK_BOTTOM))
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
