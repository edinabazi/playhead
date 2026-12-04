//! The Lyrics panel's top row: title, where the lyrics came from, the options menu
//! (`LyricsMenu.tsx`) and the button back to the library.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, AnyElement, Bounds, Context, Entity, FontWeight, IntoElement, Pixels,
    SharedString, Styled,
};
use playhead_model::lyrics::LyricsSource;

use super::panel::LyricsPanel;
use crate::stores::LyricsStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::ghost_button::{self, ghost_icon_button};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::menu::{self, Align, MenuItem, MenuMotion, MenuSpec, Placement};

const MENU: &str = "lyrics-options";
const ICON: f32 = 15.0;

/// `LyricsMenu`: 224 px, right edges lined up, 4 px (`mt-1`) under the button.
fn options(store: &Entity<LyricsStore>, custom: bool) -> MenuSpec {
    let item = |icon, label: &str, run: fn(&mut LyricsStore, &mut Context<LyricsStore>)| {
        let store = store.clone();
        MenuItem::new(icon, label.to_string()).on_select(move |_, cx| store.update(cx, run))
    };
    let menu = MenuSpec::new(224.0)
        .item(item(
            Icon::FolderOpen,
            "Choose lyrics file…",
            |store, cx| store.choose_file(cx),
        ))
        .item(item(Icon::RotateCcw, "Reload lyrics", |store, cx| {
            store.refresh(cx)
        }));
    if custom {
        menu.item(item(Icon::Music, "Use automatic lyrics", |store, cx| {
            store.use_file(None, cx)
        }))
    } else {
        menu
    }
}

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
    let open = menu::is_open(MENU, cx);
    let tooltip = (!open).then(|| SharedString::from("Lyrics options"));
    let trigger = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let probe = trigger.clone();
    div()
        // The track list header's height, so switching to lyrics keeps the line in place.
        .h(px(theme::ROW_HEAD))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::SPACE_3))
        .border_b_1()
        .border_color(theme::hairline())
        .child(icon(Icon::Captions, ICON, theme::muted()))
        .child(
            div()
                .text_style(TextStyle::Footnote)
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::ink())
                .child("Lyrics"),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(theme::SPACE_2))
                .truncate()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(status(panel, cx)),
        )
        .child(
            div()
                .on_children_prepainted(move |children, _, _| {
                    if let Some(button) = children.first() {
                        probe.set(*button);
                    }
                })
                .child(
                    // Unlike the columns button, Electron's lyrics trigger is not held lit while open.
                    ghost_icon_button(
                        MENU,
                        Icon::Ellipsis,
                        theme::ICON_BUTTON,
                        theme::ICON_STROKE,
                        false,
                        disabled,
                        tooltip,
                    )
                    .when(!disabled, |button| {
                        button.on_click(move |_, window, cx| {
                            let store = menu_store.clone();
                            let placement = Placement::Below {
                                trigger: trigger.get(),
                                align: Align::Right,
                                gap: 4.0,
                            };
                            menu::toggle(
                                MENU,
                                placement,
                                MenuMotion::Lyrics,
                                move |_| options(&store, custom),
                                window,
                                cx,
                            );
                        })
                    }),
                ),
        )
        .child(
            ghost_icon_button(
                "lyrics-close",
                Icon::X,
                theme::ICON_BUTTON,
                theme::ICON_STROKE,
                false,
                false,
                Some("Back to library".into()),
            )
            // Out past the column, so the glyph sits on its edge.
            .mr(px(-(theme::ICON_BUTTON - ghost_button::ICON) / 2.0))
            .on_click(move |_, _, cx| close_store.update(cx, |store, cx| store.close(cx))),
        )
        .into_any_element()
}
