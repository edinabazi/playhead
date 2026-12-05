//! The player's top row: cover, title and artist, then the Sound, Levels, Lyrics, sleep timer
//! and heart buttons. Levels and Lyrics show only while Settings offers them.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, App, Bounds, ClickEvent, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, RenderOnce, Styled, Window,
};
use playhead_model::motion::buttons::IconMotion;
use playhead_model::records::LibraryTrack;
use playhead_model::settings::PlayerTools;

use super::sleep_button::SleepButton;
use super::swap::{self, Shown};
use super::track_info;
use crate::theme;
use crate::widgets::heart::FavoriteHeart;
use crate::widgets::tooltip::Side;
use crate::widgets::{Icon, IconButton};
use crate::window::no_drag;

/// The player's top-row buttons and their icons.
pub const TOOL_BUTTON: f32 = 36.0;
const TOOL_ICON: f32 = 19.0;

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type ContextMenuHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

pub struct NowPlayingActions {
    pub sound: Handler,
    pub levels: Handler,
    pub lyrics: Handler,
    pub favorite: Handler,
    pub context_menu: ContextMenuHandler,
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
    pub tools: PlayerTools,
    pub sleep: SleepButton,
    /// Where the Sound button is, for the panel that hangs from it.
    pub sound_anchor: Rc<Cell<Bounds<Pixels>>>,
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
            context_menu,
        } = self.actions;
        let anchor = self.sound_anchor;
        let sound_tooltip = if self.sound_active {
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
                    .child(track_info::cover(&frame))
                    .child(track_info::title(&frame)),
            )
            .child(
                // The heart ends the row; it reaches out so its glyph sits on the column's edge.
                no_drag(div())
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(theme::SPACE_2))
                    .mr(px(-crate::widgets::heart::BLEED))
                    .when(self.tools.equalizer, |row| {
                        row.child(
                            div()
                                .on_children_prepainted(move |children, _, _| {
                                    if let Some(button) = children.first() {
                                        anchor.set(*button);
                                    }
                                })
                                .child(
                                    player_button(
                                        "sound",
                                        Icon::SlidersHorizontal,
                                        self.sound_active,
                                        sound_tooltip,
                                    )
                                    .on_click(sound),
                                ),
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
                    .child(
                        FavoriteHeart::new("player-favorite", self.favorite)
                            .tooltip_side(Side::Bottom)
                            .disabled(!has_track)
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
        .size(TOOL_BUTTON)
        .icon_size(TOOL_ICON)
        .active(active)
        .tooltip(tooltip)
}
