//! The Lyrics panel's top row: title, where the lyrics came from, the options menu
//! (`LyricsMenu.tsx`) and the button back to the library.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::Disableable;
use gpui_kit::{div, prelude::*, px, Anchor, AnyElement, Context, FontWeight, IntoElement, Styled};
use playhead_model::lyrics::LyricsSource;

use super::panel::LyricsPanel;
use crate::theme;
use crate::widgets::icon::{icon, Icon};

/// "Synced · Embedded", "Text · song.lrc" or "Loading…".
fn status(panel: &LyricsPanel, cx: &Context<LyricsPanel>) -> String {
    let store = panel.lyrics.read(cx);
    match store.result() {
        Some(result) if result.lyrics.is_some() => {
            let kind = if result.lyrics.as_ref().is_some_and(|lyrics| lyrics.synced) {
                "Synced"
            } else {
                "Text"
            };
            let source = match result.source {
                Some(LyricsSource::Embedded) => "Embedded".to_string(),
                _ => result.file_name.clone().unwrap_or_default(),
            };
            format!("{kind} · {source}")
        }
        _ if store.loading() => "Loading…".into(),
        _ => String::new(),
    }
}

pub fn header(panel: &LyricsPanel, cx: &mut Context<LyricsPanel>) -> AnyElement {
    let store = panel.lyrics.read(cx);
    let custom = store.result().is_some_and(|result| result.custom);
    let disabled = !store.local() || store.choosing();
    let menu_store = panel.lyrics.clone();
    let close_store = panel.lyrics.clone();
    div()
        .mx(px(16.0))
        .h(px(44.0))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .border_b_1()
        .border_color(theme::white(0.08))
        .child(icon(Icon::Captions, 15.0, theme::text_secondary()))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .child("Lyrics"),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(4.0))
                .truncate()
                .text_size(px(11.0))
                .text_color(theme::text_secondary())
                .child(status(panel, cx)),
        )
        .child(
            Button::new("lyrics-options")
                .ghost()
                .compact()
                .tooltip("Lyrics options")
                .disabled(disabled)
                .child(icon(Icon::Ellipsis, 16.0, theme::text_secondary()))
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    let (choose, reload, automatic) =
                        (menu_store.clone(), menu_store.clone(), menu_store.clone());
                    let menu = menu
                        .item(PopupMenuItem::new("Choose lyrics file…").on_click(
                            move |_, _, cx| choose.update(cx, |store, cx| store.choose_file(cx)),
                        ))
                        .item(
                            PopupMenuItem::new("Reload lyrics").on_click(move |_, _, cx| {
                                reload.update(cx, |store, cx| store.refresh(cx))
                            }),
                        );
                    if custom {
                        menu.item(PopupMenuItem::new("Use automatic lyrics").on_click(
                            move |_, _, cx| {
                                automatic.update(cx, |store, cx| store.use_file(None, cx))
                            },
                        ))
                    } else {
                        menu
                    }
                }),
        )
        .child(
            Button::new("lyrics-close")
                .ghost()
                .compact()
                .tooltip("Back to library")
                .child(icon(Icon::X, 14.0, theme::text_secondary()))
                .on_click(move |_, _, cx| close_store.update(cx, |store, cx| store.close(cx))),
        )
        .into_any_element()
}
