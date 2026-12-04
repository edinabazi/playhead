//! The player's cover and its title, tags and artist, swapping as `Player.tsx` does when the
//! track changes. GPUI cannot scale an element, so the cover is redrawn at its scaled size
//! around its centre; blur is left out.

use gpui_kit::{
    div, prelude::*, px, AnyElement, Div, FontWeight, IntoElement, ParentElement, SharedString,
    Styled,
};
use playhead_model::motion::track_swap::Pose;
use playhead_model::records::LibraryTrack;

use super::swap::{Frame, Shown};
use crate::theme;
use crate::widgets::artwork::Artwork;

const COVER: f32 = 64.0;

/// The 64 px cover: the old one and the new one crossfade on top of each other.
pub fn cover(frame: &Frame) -> impl IntoElement {
    let slot = div().relative().flex_none().size(px(COVER));
    match (&frame.swap, &frame.previous) {
        (Some(swap), Some(previous)) => slot
            .child(cover_layer(
                previous.track.as_ref(),
                swap.art_out.at(frame.now),
            ))
            .child(cover_layer(
                frame.current.track.as_ref(),
                swap.art_in.at(frame.now),
            )),
        _ => slot.child(artwork(frame.current.track.as_ref(), 1.0)),
    }
}

fn artwork(track: Option<&LibraryTrack>, scale: f32) -> AnyElement {
    let (size, radius, icon) = (COVER * scale, 12.0 * scale, 24.0 * scale);
    match track {
        Some(track) => Artwork::sized(track, size, radius, icon).into_any_element(),
        None => Artwork::empty(size, radius, icon).into_any_element(),
    }
}

fn cover_layer(track: Option<&LibraryTrack>, pose: Pose) -> impl IntoElement {
    let inset = (COVER - COVER * pose.scale) / 2.0;
    div()
        .absolute()
        .left(px(inset))
        .top(px(inset + pose.y))
        .opacity(pose.opacity)
        .child(artwork(track, pose.scale))
}

/// The title block: the old one leaves before the new one comes in.
pub fn title(frame: &Frame) -> impl IntoElement {
    let Some(swap) = &frame.swap else {
        return block(&frame.current, None, None);
    };
    if frame.now < swap.title_swap_at {
        if let Some(previous) = &frame.previous {
            return shifted(block(previous, None, None), swap.title_out.at(frame.now));
        }
    }
    let (row, artist) = (swap.row_in.at(frame.now), swap.artist_in.at(frame.now));
    shifted(
        block(&frame.current, Some(row), Some(artist)),
        swap.title_in.at(frame.now),
    )
}

fn shifted(element: Div, pose: Pose) -> Div {
    element.relative().top(px(pose.y)).opacity(pose.opacity)
}

fn block(shown: &Shown, row: Option<Pose>, artist_pose: Option<Pose>) -> Div {
    let (title, artist) = match &shown.track {
        Some(track) => (
            track.display_title().to_string(),
            track.display_artist().to_string(),
        ),
        None => (
            "No track selected".to_string(),
            "Double-click a track to play".to_string(),
        ),
    };
    let maybe = |element: Div, pose: Option<Pose>| match pose {
        Some(pose) => shifted(element, pose),
        None => element,
    };
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .child(maybe(
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(16.0 * 1.2))
                        .child(SharedString::from(title)),
                )
                .children(tag_pills(&shown.tags)),
            row,
        ))
        .child(maybe(
            div()
                .mt(px(2.0))
                .truncate()
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(14.0 * 1.25))
                .text_color(theme::text_secondary())
                .child(SharedString::from(artist)),
            artist_pose,
        ))
}

fn pill(text: String) -> impl IntoElement {
    div()
        .flex_none()
        .max_w(px(92.0))
        .truncate()
        .rounded_full()
        .border_1()
        .border_color(theme::white(0.10))
        .bg(theme::white(0.045))
        .px(px(8.0))
        .py(px(4.0))
        .text_size(px(theme::TEXT_XS))
        .font_weight(FontWeight::MEDIUM)
        .line_height(px(theme::TEXT_XS))
        .text_color(theme::text_secondary())
        .child(text)
}

fn tag_pills(tags: &[String]) -> Option<impl IntoElement> {
    if tags.is_empty() {
        return None;
    }
    let hidden = tags.len().saturating_sub(3);
    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .children(tags.iter().take(3).map(|tag| pill(tag.clone())))
            .when(hidden > 0, |row| row.child(pill(format!("+{hidden}")))),
    )
}
