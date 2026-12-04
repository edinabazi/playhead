//! The player's top row: cover, title and artist, then the Sound, Levels, Lyrics and heart
//! buttons (`Player.tsx`).

use gpui_kit::{div, px, App, ClickEvent, IntoElement, ParentElement, RenderOnce, Styled, Window};
use playhead_model::motion::buttons::IconMotion;
use playhead_model::records::LibraryTrack;

use super::swap::{self, Shown};
use super::track_info;
use crate::theme;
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let has_track = self.track.is_some();
        let shown = Shown {
            track: self.track,
            tags: self.tags,
        };
        let frame = swap::frame(shown, window, cx);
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
                    .child(track_info::cover(&frame))
                    .child(track_info::title(&frame)),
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
