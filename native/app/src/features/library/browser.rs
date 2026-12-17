//! The Artists and Albums lists in library mode (`LibraryBrowser.tsx`): track-list rows (art, a
//! body title over a footnote line, a caption count), click to select, double-click to open.

use gpui_kit::{
    div, prelude::*, px, uniform_list, Context, Entity, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Window,
};
use playhead_core::library::{AlbumSummary, ArtistSummary};
use playhead_model::records::{SelectedSource, SourceType};

use super::collection_art::collection_art;
use crate::stores::{LibraryEvent, LibraryStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};

/// The chevron's box and glyph at a row's end.
const CHEVRON_BOX: f32 = 32.0;
const CHEVRON: f32 = 16.0;

enum Items {
    Artists(Vec<ArtistSummary>),
    Albums(Vec<AlbumSummary>),
}

pub struct LibraryBrowser {
    library: Entity<LibraryStore>,
    items: Items,
    selected: Option<String>,
    _subscription: Subscription,
}

impl LibraryBrowser {
    pub fn new(library: Entity<LibraryStore>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&library, |this, _, event, cx| {
            if matches!(
                event,
                LibraryEvent::SourceChanged | LibraryEvent::TracksChanged
            ) {
                this.reload(cx);
            }
        });
        let mut this = Self {
            library,
            items: Items::Artists(Vec::new()),
            selected: None,
            _subscription: subscription,
        };
        this.reload(cx);
        this
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let kind = library
            .shell()
            .selected_source
            .as_ref()
            .map(|source| source.kind);
        let store = library.store();
        // Only run the GROUP BY artists/albums query when one of those views is actually shown;
        // avoids scanning 100k tracks on startup and on every folder/playlist click.
        self.items = match kind {
            Some(SourceType::LibraryAlbums) => Items::Albums(
                store
                    .albums(None, 0, u32::MAX as u64)
                    .map(|page| page.items)
                    .unwrap_or_default(),
            ),
            Some(SourceType::LibraryArtists) => Items::Artists(
                store
                    .artists(None, 0, u32::MAX as u64)
                    .map(|page| page.items)
                    .unwrap_or_default(),
            ),
            _ => Items::Artists(Vec::new()),
        };
        self.selected = None;
        cx.notify();
    }

    fn len(&self) -> usize {
        match &self.items {
            Items::Artists(items) => items.len(),
            Items::Albums(items) => items.len(),
        }
    }

    fn click(&mut self, id: String, double: bool, cx: &mut Context<Self>) {
        if double {
            let kind = if matches!(self.items, Items::Artists(_)) {
                SourceType::LibraryArtist
            } else {
                SourceType::LibraryAlbum
            };
            self.library.update(cx, |library, cx| {
                library.select(SelectedSource::new(kind, Some(id)), cx)
            });
        } else {
            self.selected = Some(id);
            cx.notify();
        }
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let (id, art, title, subtitle, count) = match &self.items {
            Items::Artists(items) => {
                let artist = items.get(index)?;
                let srcs = if artist.artwork_srcs.is_empty() {
                    artist.artwork_src.iter().cloned().collect()
                } else {
                    artist.artwork_srcs.clone()
                };
                (
                    artist.id.clone(),
                    collection_art(&srcs, Icon::User, theme::ART_ROW, theme::RADIUS_SM)
                        .into_any_element(),
                    artist.name.clone(),
                    "Artist".to_string(),
                    artist.track_count,
                )
            }
            Items::Albums(items) => {
                let album = items.get(index)?;
                let subtitle = [
                    Some(album.artist.clone()).filter(|a| !a.is_empty()),
                    album.year.map(|y| y.to_string()),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
                let srcs: Vec<String> = album.artwork_src.iter().cloned().collect();
                (
                    album.id.clone(),
                    collection_art(&srcs, Icon::Music, theme::ART_ROW, theme::RADIUS_SM)
                        .into_any_element(),
                    album.title.clone(),
                    subtitle,
                    album.track_count,
                )
            }
        };
        let selected = self.selected.as_deref() == Some(id.as_str());
        let entity = cx.entity();
        let click_id = id.clone();
        Some(
            div()
                .id(SharedString::from(format!("collection-{id}")))
                .relative()
                .w_full()
                .flex()
                .items_center()
                .h(px(theme::ROW_TRACK))
                .px(px(theme::ROW_INSET))
                .rounded(px(theme::RADIUS_SM))
                .when(selected, |row| row.bg(theme::wash_tint()))
                .when(!selected, |row| {
                    crate::window::native_layers::row_hover(
                        row,
                        crate::window::native_layers::HoverScope::Browser,
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(px(theme::ART_TEXT_GAP))
                        .pr(px(theme::SPACE_8))
                        .child(art)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .text_style(TextStyle::Body)
                                        .text_color(theme::ink())
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_style(TextStyle::Footnote)
                                        .text_color(theme::muted())
                                        .child(subtitle),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(theme::SPACE_3))
                        .text_style(TextStyle::Caption)
                        .text_color(theme::muted())
                        .child(format!(
                            "{count} {}",
                            if count == 1 { "track" } else { "tracks" }
                        ))
                        .child(
                            div()
                                .flex()
                                .size(px(CHEVRON_BOX))
                                .mr(px(-(CHEVRON_BOX - CHEVRON) / 2.0))
                                .items_center()
                                .justify_center()
                                .child(icon(Icon::ChevronRight, CHEVRON, theme::muted())),
                        ),
                )
                .on_click(move |event, _, cx| {
                    let double = event.click_count() >= 2;
                    entity.update(cx, |this, cx| this.click(click_id.clone(), double, cx));
                })
                .into_any_element(),
        )
    }
}

impl Render for LibraryBrowser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The app draws this view cached, which lays its root out on its own rather than as a
        // flex child, so the list sits in a column that fills the slot and keeps its margins.
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(crate::window::native_layers::begin_hover_scope(
                crate::window::native_layers::HoverScope::Browser,
            ))
            .child(
            uniform_list(
                "library-browser",
                self.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                    range.filter_map(|index| this.row(index, cx)).collect()
                }),
            )
            .flex_1()
            .mx(px(-theme::ROW_INSET))
            .pb(px(theme::SIDEBAR_INSET)),
        )
    }
}
