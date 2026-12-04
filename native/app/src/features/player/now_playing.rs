//! The player's top row: cover, title and artist, then the Sound, Levels, Lyrics and heart
//! buttons (`Player.tsx`).

use gpui_kit::{
    div, prelude::*, px, App, ClickEvent, FontWeight, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};
use playhead_model::motion::buttons::IconMotion;
use playhead_model::records::LibraryTrack;

use crate::theme;
use crate::widgets::artwork::Artwork;
use crate::widgets::{Icon, IconButton};
use crate::window::no_drag;

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

pub struct NowPlayingActions {
    pub sound: Handler,
    pub levels: Handler,
    pub lyrics: Handler,
    pub favorite: Handler,
}

#[derive(IntoElement)]
pub struct NowPlaying {
    pub track: Option<LibraryTrack>,
    pub favorite: bool,
    /// Names of the tags holding the track; three show, then `+N`.
    pub tags: Vec<String>,
    pub sound_active: bool,
    pub levels_open: bool,
    pub lyrics_open: bool,
    pub actions: NowPlayingActions,
}

impl RenderOnce for NowPlaying {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let has_track = self.track.is_some();
        let (title, artist) = match &self.track {
            Some(track) => (
                track.display_title().to_string(),
                track.display_artist().to_string(),
            ),
            None => (
                "No track selected".to_string(),
                "Double-click a track to play".to_string(),
            ),
        };
        let cover = match &self.track {
            Some(track) => Artwork::sized(track, 64.0, 12.0, 24.0).into_any_element(),
            None => Artwork::empty(64.0, 12.0, 24.0).into_any_element(),
        };
        let NowPlayingActions {
            sound,
            levels,
            lyrics,
            favorite,
        } = self.actions;
        let heart = if self.favorite {
            Icon::HeartFilled
        } else {
            Icon::Heart
        };
        div()
            .flex()
            .h(px(64.0))
            .items_center()
            .gap(px(12.0))
            // Electron leaves only the gaps around these two groups draggable.
            .child(
                no_drag(div())
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(12.0))
                    .child(cover)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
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
                                    .children(tag_pills(&self.tags)),
                            )
                            .child(
                                div()
                                    .mt(px(2.0))
                                    .truncate()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .line_height(px(14.0 * 1.25))
                                    .text_color(theme::text_secondary())
                                    .child(SharedString::from(artist)),
                            ),
                    ),
            )
            .child(
                no_drag(div())
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        player_button(
                            "sound",
                            Icon::SlidersHorizontal,
                            self.sound_active,
                            if self.sound_active {
                                "Hide equalizer"
                            } else {
                                "Show equalizer"
                            },
                        )
                        .on_click(sound),
                    )
                    .child(
                        player_button(
                            "levels",
                            Icon::Gauge,
                            self.levels_open,
                            if self.levels_open {
                                "Hide levels"
                            } else {
                                "Show levels"
                            },
                        )
                        .on_click(levels),
                    )
                    .child(
                        player_button(
                            "lyrics",
                            Icon::Captions,
                            self.lyrics_open,
                            if self.lyrics_open {
                                "Hide lyrics"
                            } else {
                                "Show lyrics"
                            },
                        )
                        .disabled(!has_track)
                        .on_click(lyrics),
                    )
                    .child(
                        IconButton::new("player-favorite", heart)
                            .plain()
                            .size(28.0)
                            .icon_size(18.0)
                            .color(if self.favorite {
                                theme::primary()
                            } else {
                                theme::text_secondary()
                            })
                            .disabled(!has_track)
                            .tooltip(if self.favorite {
                                "Remove from Loved"
                            } else {
                                "Add to Loved"
                            })
                            .on_click(favorite),
                    ),
            )
    }
}

/// The player's 36 px round buttons: muted, primary when on.
pub fn player_button(
    id: &'static str,
    icon: Icon,
    active: bool,
    tooltip: &'static str,
) -> IconButton {
    IconButton::new(id, icon)
        .halo(IconMotion::Default)
        .size(36.0)
        .icon_size(19.0)
        .active(active)
        .tooltip(tooltip)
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
