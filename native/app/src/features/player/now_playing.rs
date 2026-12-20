//! The player's top row: cover, title and artist, then the output, Sound, Levels, Lyrics,
//! sleep timer and heart buttons. Levels and Lyrics show only while Settings offers them.

use gpui_kit::{
    div, prelude::*, px, App, ClickEvent, Entity, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, RenderOnce, Styled, Window,
};
use playhead_model::motion::buttons::IconMotion;
use playhead_model::records::LibraryTrack;
use playhead_model::settings::PlayerTools;

use super::cast_button::CastButton;
use super::comment_composer::CommentComposer;
use super::sleep_button::SleepButton;
use super::swap::{self, Shown};
use super::track_info;
use crate::theme;
use crate::widgets::heart::FavoriteHeart;
use crate::widgets::tooltip::{self, Side};
use crate::widgets::{Icon, IconButton};
use crate::window::no_drag;

/// The player's top-row buttons and their icons.
pub const TOOL_BUTTON: f32 = 36.0;
pub const TOOL_ICON: f32 = 19.0;

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type ContextMenuHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

pub struct NowPlayingActions {
    /// Clicking the cover brings the playing track into view in the list.
    pub reveal: Handler,
    pub sound: Handler,
    pub levels: Handler,
    pub lyrics: Handler,
    pub favorite: Handler,
    pub context_menu: ContextMenuHandler,
}

#[derive(IntoElement)]
pub struct NowPlaying {
    pub track: Option<LibraryTrack>,
    pub track_changed_at: Option<f64>,
    pub favorite: bool,
    /// Names of the tags holding the track; three show, then `+N`.
    pub tags: Vec<String>,
    /// Whether the Sound card is open: the button is lit, and its tooltip says Hide.
    pub sound_open: bool,
    pub levels_open: bool,
    pub lyrics_open: bool,
    pub tools: PlayerTools,
    /// Where the sound goes: this Mac's outputs, AirPlay and DLNA speakers.
    pub cast: CastButton,
    pub comment_composer: Entity<CommentComposer>,
    pub sleep: SleepButton,
    pub actions: NowPlayingActions,
}

impl RenderOnce for NowPlaying {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let has_track = self.track.is_some();
        let in_library = self
            .track
            .as_ref()
            .is_some_and(|t| !crate::stores::playback::is_external_track_id(&t.id));
        let shown = Shown {
            track: self.track,
            tags: self.tags,
        };
        let frame = swap::frame(shown, self.track_changed_at, window, cx);
        let NowPlayingActions {
            reveal,
            sound,
            levels,
            lyrics,
            favorite,
            context_menu,
        } = self.actions;
        let sound_tooltip = if self.sound_open {
            "Hide sound"
        } else {
            "Show sound"
        };
        div()
            .flex()
            .h(px(theme::ART_PLAYER))
            .items_center()
            .gap(px(theme::SPACE_5))
            // Electron leaves only the gaps around these two groups draggable.
            .child(
                no_drag(div())
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(theme::SPACE_5))
                    .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                        context_menu(event, window, cx);
                    })
                    .child(cover_button(
                        track_info::cover(&frame),
                        in_library,
                        reveal,
                        window,
                        cx,
                    ))
                    .child(track_info::title(&frame)),
            )
            .child(
                // The heart ends the row; it reaches out so its glyph sits on the column's edge.
                no_drag(div())
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(theme::SPACE_2))
                    .mr(px(-((TOOL_BUTTON - TOOL_ICON) / 2.0)))
                    .child(self.cast)
                    .when(self.tools.equalizer, |row| {
                        row.child(
                            player_button(
                                "sound",
                                Icon::SlidersHorizontal,
                                self.sound_open,
                                sound_tooltip,
                            )
                            .on_click(sound),
                        )
                    })
                    .when(self.tools.level_meters, |row| {
                        row.child(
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
                    })
                    .when(self.tools.lyrics, |row| {
                        row.child(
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
                    })
                    .child(self.sleep)
                    .child(self.comment_composer)
                    .child(
                        FavoriteHeart::new("player-favorite", self.favorite)
                            .size(TOOL_BUTTON)
                            .icon_size(TOOL_ICON)
                            .halo()
                            .tooltip_side(Side::Bottom)
                            .disabled(!in_library)
                            .on_click(favorite),
                    ),
            )
    }
}

/// The cover is a button, as in `Player.tsx`: it jumps to the playing track in the list.
fn cover_button(
    cover: impl IntoElement,
    has_track: bool,
    reveal: Handler,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let button = div().id("player-cover").flex_none().child(cover);
    if !has_track {
        return button;
    }
    let button = button.cursor_pointer().on_click(move |event, window, cx| {
        cx.stop_propagation();
        reveal(event, window, cx);
    });
    tooltip::tooltip(
        button,
        "Jump to currently playing song",
        (Side::Bottom, 8.0),
        false,
        window,
        cx,
    )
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
        .size(TOOL_BUTTON)
        .icon_size(TOOL_ICON)
        .active(active)
        .tooltip(tooltip)
}
