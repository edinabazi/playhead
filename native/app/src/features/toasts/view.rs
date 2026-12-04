//! The toast stack (`sonner.tsx` and `action-toasts.tsx`), bottom right, newest at the bottom.

use gpui_kit::{
    deferred, div, px, Context, Entity, FontWeight, IntoElement, ParentElement, Render, Styled,
    Window,
};
use playhead_model::actions::Tone;

use crate::stores::toasts::{ToastItem, ToastKind, ToastStore};
use crate::theme;
use crate::widgets::artwork::Artwork;
use crate::widgets::icon::{icon, Icon};

pub struct Toasts {
    store: Entity<ToastStore>,
}

impl Toasts {
    pub fn new(store: Entity<ToastStore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store }
    }
}

fn card(width: f32) -> gpui_kit::Div {
    div()
        .w(px(width))
        .rounded(px(18.0))
        .border_1()
        .border_color(theme::border())
        .bg(theme::sound_panel_background())
        .shadow_xl()
        .text_color(theme::foreground())
}

fn message(text: &str, tone: Tone) -> impl IntoElement {
    let symbol = match tone {
        Tone::Success => Icon::CircleCheck,
        Tone::Info => Icon::Info,
        Tone::Error => Icon::OctagonX,
    };
    card(356.0)
        .flex()
        .items_center()
        .gap(px(6.0))
        .p(px(16.0))
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .child(
            div()
                .flex_none()
                .child(icon(symbol, 16.0, theme::foreground())),
        )
        .child(div().flex_1().min_w_0().child(text.to_string()))
}

fn track(
    action: &str,
    track: &playhead_model::records::LibraryTrack,
    detail: Option<&str>,
) -> impl IntoElement {
    let line = |text: String, size: f32, weight: FontWeight, color| {
        div()
            .mt(px(2.0))
            .truncate()
            .text_size(px(size))
            .line_height(px(16.0))
            .font_weight(weight)
            .text_color(color)
            .child(text)
    };
    card(320.0)
        .rounded(px(20.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .p(px(12.0))
        .child(Artwork::sized(track, 48.0, 14.0, 20.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::primary())
                        .child(action.to_string()),
                )
                .child(line(
                    track.display_title().to_string(),
                    13.0,
                    FontWeight::SEMIBOLD,
                    theme::foreground(),
                ))
                .child(line(
                    detail
                        .map(str::to_string)
                        .unwrap_or_else(|| track.display_artist().to_string()),
                    12.0,
                    FontWeight::MEDIUM,
                    theme::text_secondary(),
                )),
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
    card(320.0)
        .rounded(px(20.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .p(px(12.0))
        .child(
            div()
                .flex_none()
                .size(px(48.0))
                .rounded(px(14.0))
                .bg(theme::tile_background())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::primary())
                .child(initial),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::primary())
                        .child("Folder added"),
                )
                .child(
                    div()
                        .mt(px(2.0))
                        .truncate()
                        .text_size(px(13.0))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.to_string()),
                )
                .child(
                    div()
                        .mt(px(2.0))
                        .truncate()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::text_secondary())
                        .child(count),
                ),
        )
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
                .gap(px(8.0))
                .children(items),
        )
        .with_priority(3)
        .into_any_element()
    }
}
