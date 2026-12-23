//! The heading of an artist's or album's page: a back button, the artwork, and the name as a
//! title between its kind and a footnote summary. Unboxed, like every page heading.

use gpui_kit::{
    div, prelude::*, px, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled,
    Subscription, Window,
};
use playhead_model::records::{SelectedSource, SourceType};

use super::collection_art::collection_art;
use crate::stores::{LibraryEvent, LibraryStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};

/// The back button's chevron, and how far its stroke sits inside the icon's box (Lucide draws
/// it from 9 to 15 of 24). The button reaches out past the column by both, so the stroke sits
/// on the column's edge.
const BACK_ICON: f32 = 16.0;
const BACK_STROKE_INSET: f32 = BACK_ICON * 9.0 / 24.0;
const BACK_BLEED: f32 = (theme::ICON_BUTTON - BACK_ICON) / 2.0 + BACK_STROKE_INSET;

/// What the page is about. Reading it lists every artist or album in the library, so it is read
/// when the page or the library changes, not each time the window draws.
#[derive(Clone, Debug, PartialEq)]
struct Detail {
    back: SourceType,
    kind: &'static str,
    placeholder: Icon,
    title: SharedString,
    subtitle: SharedString,
    artwork: Vec<String>,
}

impl Detail {
    fn load(library: &LibraryStore) -> Option<Self> {
        let source = library.shell().selected_source.as_ref()?;
        let id = source.id.as_deref()?;
        let store = library.store();
        match source.kind {
            SourceType::LibraryArtist => {
                let artists = store.artists(None, 0, u32::MAX as u64).ok()?.items;
                let artist = artists.into_iter().find(|artist| artist.id == id)?;
                Some(Self {
                    back: SourceType::LibraryArtists,
                    kind: "Artist",
                    placeholder: Icon::User,
                    title: artist.name.into(),
                    subtitle: tracks(artist.track_count).into(),
                    artwork: if artist.artwork_srcs.is_empty() {
                        artist.artwork_src.into_iter().collect()
                    } else {
                        artist.artwork_srcs
                    },
                })
            }
            SourceType::LibraryAlbum => {
                let albums = store.albums(None, 0, u32::MAX as u64).ok()?.items;
                let album = albums.into_iter().find(|album| album.id == id)?;
                let subtitle = [album.artist, tracks(album.track_count)]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                Some(Self {
                    back: SourceType::LibraryAlbums,
                    kind: "Album",
                    placeholder: Icon::Music,
                    title: album.title.into(),
                    subtitle: subtitle.into(),
                    artwork: album.artwork_src.into_iter().collect(),
                })
            }
            _ => None,
        }
    }
}

pub struct DetailHeader {
    library: Entity<LibraryStore>,
    detail: Option<Detail>,
    _subscription: Subscription,
}

impl DetailHeader {
    pub fn new(library: Entity<LibraryStore>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&library, |this, library, event, cx| {
            if !matches!(
                event,
                LibraryEvent::SourceChanged | LibraryEvent::TracksChanged
            ) {
                return;
            }
            let detail = Detail::load(library.read(cx));
            if this.detail != detail {
                this.detail = detail;
                cx.notify();
            }
        });
        let detail = Detail::load(library.read(cx));
        Self {
            library,
            detail,
            _subscription: subscription,
        }
    }
}

impl Render for DetailHeader {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let Some(detail) = self.detail.clone() else {
            return div();
        };
        let library = self.library.clone();
        let art = collection_art(
            &detail.artwork,
            detail.placeholder,
            theme::ART_PLAYER,
            theme::RADIUS_SM,
        );
        div()
            .flex()
            .flex_none()
            .pb(px(theme::SPACE_6))
            .items_center()
            .gap(px(theme::SPACE_5))
            .child(
                div()
                    .id("detail-back")
                    .flex()
                    .flex_none()
                    .size(px(theme::ICON_BUTTON))
                    .ml(px(-BACK_BLEED))
                    .mr(px(-theme::SPACE_2))
                    .items_center()
                    .justify_center()
                    .rounded(px(theme::RADIUS_FULL))
                    .hover(|s| s.bg(theme::hover_tint()))
                    .child(icon(Icon::ChevronLeft, BACK_ICON, theme::muted()))
                    .on_click(move |_, _, cx| {
                        library.update(cx, |library, cx| {
                            library.select(SelectedSource::new(detail.back, None), cx)
                        })
                    }),
            )
            .child(art)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme::muted())
                            .child(detail.kind),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Title)
                            .text_color(theme::ink())
                            .child(detail.title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
                            .child(detail.subtitle),
                    ),
            )
    }
}

fn tracks(count: u64) -> String {
    format!("{count} {}", if count == 1 { "track" } else { "tracks" })
}
