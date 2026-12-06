//! The player's cover and its title, tags and artist, swapping as `Player.tsx` does when the
//! track changes. GPUI cannot scale an element, so the cover is redrawn at its scaled size
//! around its centre; blur is left out.

use gpui_kit::{
    div, prelude::*, px, svg, AnyElement, BoxShadow, Div, IntoElement, ParentElement, SharedString,
    Styled,
};
use playhead_model::motion::track_swap::Pose;
use playhead_model::records::LibraryTrack;

use super::swap::{Frame, Shown};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::artwork::Artwork;
use crate::widgets::icon::Icon;

/// A tag pill's widest.
const PILL_MAX_WIDTH: f32 = 92.0;

const COVER: f32 = theme::ART_PLAYER;

/// The 56 px cover: the old one and the new one crossfade on top of each other.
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
    let (size, radius, icon) = (COVER * scale, theme::RADIUS_SM * scale, 22.0 * scale);
    match track {
        Some(track) if track.is_soundcloud() => div()
            .relative()
            .size(px(size))
            .child(Artwork::sized(track, size, radius, icon))
            .child(soundcloud_badge(scale))
            .into_any_element(),
        Some(track) => Artwork::sized(track, size, radius, icon).into_any_element(),
        None => Artwork::empty(size, radius, icon).into_any_element(),
    }
}

/// The SoundCloud badge on a SoundCloud track's cover, as `TrackArtwork.tsx` draws it: an orange
/// square over the bottom-right corner, nudged a little past it, with the cloud in white.
fn soundcloud_badge(scale: f32) -> impl IntoElement {
    const SIZE: f32 = 20.0;
    const RADIUS: f32 = 6.0;
    /// How far the badge sits past the cover's corner (`translate-1/12`).
    const OVERHANG: f32 = SIZE / 12.0;
    /// The cloud is 75 × 33.5; it fills about three quarters of the badge's width.
    const MARK_WIDTH: f32 = SIZE * 0.72;
    const MARK_HEIGHT: f32 = MARK_WIDTH * 33.51 / 75.0;
    let size = SIZE * scale;
    div()
        .absolute()
        .right(px(-OVERHANG * scale))
        .bottom(px(-OVERHANG * scale))
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS * scale))
        .bg(theme::soundcloud())
        .shadow(vec![
            BoxShadow::new(px(0.0), px(0.0), theme::alpha(gpui_kit::black(), 0.32))
                .spread_radius(px(1.0)),
            BoxShadow::new(
                px(0.0),
                px(4.0 * scale),
                theme::alpha(gpui_kit::black(), 0.28),
            )
            .blur_radius(px(10.0 * scale)),
        ])
        .child(
            svg()
                .path(Icon::SoundCloud.path())
                .w(px(MARK_WIDTH * scale))
                .h(px(MARK_HEIGHT * scale))
                .flex_none()
                .text_color(gpui_kit::white()),
        )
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
                .gap(px(theme::SPACE_3))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_style(TextStyle::Callout)
                        .text_color(theme::ink())
                        .child(SharedString::from(title)),
                )
                .children(tag_pills(&shown.tags)),
            row,
        ))
        .child(maybe(
            div()
                .truncate()
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .child(SharedString::from(artist)),
            artist_pose,
        ))
}

fn pill(text: String) -> impl IntoElement {
    div()
        .flex_none()
        .max_w(px(PILL_MAX_WIDTH))
        .truncate()
        .rounded(px(theme::RADIUS_FULL))
        .bg(theme::wash_tint())
        .px(px(theme::SPACE_3))
        .py(px(theme::SPACE_1))
        .text_style(TextStyle::Caption)
        .text_color(theme::muted())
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
            .gap(px(theme::SPACE_2))
            .children(tags.iter().take(3).map(|tag| pill(tag.clone())))
            .when(hidden > 0, |row| row.child(pill(format!("+{hidden}")))),
    )
}
