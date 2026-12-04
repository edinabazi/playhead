//! The Artists and Albums lists in library mode (`LibraryBrowser.tsx`): 54 px rows, click to
//! select, double-click to open.

use gpui_kit::{
    div, prelude::*, px, uniform_list, Context, Entity, FontWeight, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Window,
};
use playhead_core::library::{AlbumSummary, ArtistSummary};
use playhead_model::records::{SelectedSource, SourceType};

use super::collection_art::collection_art;
use crate::stores::{LibraryEvent, LibraryStore};
use crate::theme;
use crate::widgets::icon::{icon, Icon};

const ROW_HEIGHT: f32 = 54.0;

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
        self.items = match kind {
            Some(SourceType::LibraryAlbums) => Items::Albums(
                store
                    .albums(None, 0, u32::MAX as u64)
                    .map(|page| page.items)
                    .unwrap_or_default(),
            ),
            _ => Items::Artists(
                store
                    .artists(None, 0, u32::MAX as u64)
                    .map(|page| page.items)
                    .unwrap_or_default(),
            ),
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
                    collection_art(&srcs, Icon::User, 40.0, 12.0).into_any_element(),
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
                    collection_art(&srcs, Icon::Music, 40.0, 12.0).into_any_element(),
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
                .group("collection-row")
                .w_full()
                .flex()
                .items_center()
                .h(px(ROW_HEIGHT))
                .px(px(10.0))
                .rounded(px(16.0))
                .when(selected, |row| row.bg(theme::white(0.15)))
                .when(!selected, |row| row.hover(|s| s.bg(theme::white(0.045))))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(px(12.0))
                        .pr(px(24.0))
                        .child(art)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .line_height(px(14.0 * 1.18))
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .mt(px(4.0))
                                        .truncate()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .line_height(px(13.0 * 1.25))
                                        .text_color(theme::text_secondary())
                                        .child(subtitle),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(if matches!(self.items, Items::Albums(_)) {
                            16.0
                        } else {
                            0.0
                        }))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::text_secondary())
                        .child(format!(
                            "{count} {}",
                            if count == 1 { "track" } else { "tracks" }
                        ))
                        .child(
                            div()
                                .flex()
                                .size(px(32.0))
                                .items_center()
                                .justify_center()
                                .child(icon(Icon::ChevronRight, 17.0, theme::text_secondary())),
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
        uniform_list(
            "library-browser",
            self.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|index| this.row(index, cx)).collect()
            }),
        )
        .flex_1()
        .pr(px(8.0))
    }
}
