//! One 56 px track row: the number or the playing bars, the columns, the heart and the "…" menu.
//! The playing track's title is medium weight; selection and hover tint the see-through card.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, prelude::*, px, AnimationExt, AnyElement, App, Bounds, ClickEvent, ElementId,
    Entity, IntoElement, MouseButton, Pixels, RenderOnce, SharedString, Styled, Window,
};
use playhead_model::harmonic::{HarmonicMatchMode, MatchStrength};
use playhead_model::list::DropEdge;
use playhead_model::motion::Transition;
use playhead_model::records::LibraryTrack;
use playhead_model::settings::{BpmRange, KeyNotation};
use playhead_model::track_list::TrackColumn;

use super::drag::DraggedTracks;
use super::layout::{ColumnLayout, CELL_GAP, INDEX_WIDTH};
use super::reorder;
use super::row_menu::{self, RowMenuState};
use super::track_list::{RowAction, TrackList};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::artwork::Artwork;
use crate::widgets::drag_pill::DragPill;
use crate::widgets::drop_line::drop_line;
use crate::widgets::heart::FavoriteHeart;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::menu::{self, Align, MenuMotion, Placement};
use crate::widgets::motion::{self, Track};
use crate::widgets::now_playing::{bars_time, NowPlayingBars};

/// The row menu's trigger, and how far the index and the playing bars slide as they swap.
const MENU_TRIGGER: f32 = 18.0;
const SWAP_SLIDE: f32 = 3.0;

/// Screen-space geometry of the active playing row's 16×16 bars slot and its enclosing scroll
/// viewport clip mask, written by `TrackRow` on prepaint and painted by a sibling overlay so
/// animating the 4 bars never busts `TrackList`'s `.cached(...)` output (#82).
#[derive(Clone, Copy)]
pub struct ActiveBarsGeometry {
    pub slot: Bounds<Pixels>,
    pub clip: Bounds<Pixels>,
}

#[derive(Clone, Default)]
pub struct ActiveBarsSlot {
    inner: Rc<Cell<Option<ActiveBarsGeometry>>>,
}

impl ActiveBarsSlot {
    pub fn set(&self, slot: Bounds<Pixels>, clip: Bounds<Pixels>) {
        self.inner.set(Some(ActiveBarsGeometry { slot, clip }));
    }

    pub fn clear(&self) {
        self.inner.set(None);
    }

    pub fn get(&self) -> Option<ActiveBarsGeometry> {
        self.inner.get()
    }
}

#[derive(IntoElement)]
pub struct TrackRow {
    pub index: usize,
    /// The rows of an unsorted playlist take dropped tracks to reorder it.
    pub reorderable: bool,
    pub drop_edge: Option<DropEdge>,
    pub track: LibraryTrack,
    pub layout: Rc<ColumnLayout>,
    pub musical_key: Option<String>,
    /// How keys and tempos read (Settings › DJ).
    pub notation: KeyNotation,
    pub bpm_range: BpmRange,
    pub active: bool,
    pub playing: bool,
    /// The list's last play/pause flip, which this row animates if it is the active one.
    pub play_swap: Option<(u64, f64)>,
    /// Shared slot where the active playing row records its 16×16 bars geometry for the sibling
    /// overlay canvas.
    pub active_bars: ActiveBarsSlot,
    pub selected: bool,
    pub favorite: bool,
    pub harmonic_mode: HarmonicMatchMode,
    pub harmonic_match: MatchStrength,
    pub bpm_matched: bool,
    pub key_matched: bool,
    pub list: Entity<TrackList>,
    pub drag_ids: Arc<[String]>,
    pub menu: RowMenuState,
}

impl TrackRow {
    fn action(
        list: &Entity<TrackList>,
        action: RowAction,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let list = list.clone();
        move |_, _, cx| {
            cx.stop_propagation();
            list.update(cx, |list, cx| list.run(action.clone(), cx));
        }
    }

    fn index_cell(&self, window: &Window, cx: &App) -> impl IntoElement {
        let cell = div()
            .relative()
            .flex()
            .flex_none()
            .w(px(INDEX_WIDTH))
            .h(px(theme::SPACE_6))
            .items_center()
            .text_style(TextStyle::Caption)
            .text_color(if self.active {
                theme::ink()
            } else {
                theme::muted()
            });
        let number = (self.index + 1).to_string();
        if !self.active {
            return cell.child(number).into_any_element();
        }
        // Only the play/pause crossfade draws the bars here, and the list redraws every frame
        // while it runs, so they keep moving on the overlay's clock and hand over without a jump.
        let time = bars_time(window, cx);
        let content = |bars: bool| -> AnyElement {
            if bars {
                NowPlayingBars::new(time).into_any_element()
            } else {
                number.clone().into_any_element()
            }
        };
        // `TrackListRow.tsx`: inside the active row the number and the bars crossfade when
        // play/pause flips; the bars slide 3 px in from the left and out to the right.
        match self.play_swap {
            Some((swap, at)) if !motion::reduced(cx) && motion::now() - at < SWAP_LENGTH => {
                self.active_bars.clear();
                // The swap's own animations end before `SWAP_LENGTH`; keep drawing until it is
                // over so the bars never stand still before the overlay takes them.
                window.request_animation_frame();
                cell.child(swap_layer(
                    content(!self.playing),
                    !self.playing,
                    swap,
                    false,
                    cx,
                ))
                .child(swap_layer(
                    content(self.playing),
                    self.playing,
                    swap,
                    true,
                    cx,
                ))
                .into_any_element()
            }
            _ if self.playing && !motion::reduced(cx) => {
                let slot = self.active_bars.clone();
                cell.child(
                    canvas(
                        move |bounds, window, _| {
                            slot.set(bounds, window.content_mask().bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .size(px(16.0)),
                )
                .into_any_element()
            }
            _ => {
                self.active_bars.clear();
                cell.child(content(self.playing)).into_any_element()
            }
        }
    }

    fn title_cell(&self, width: Option<f32>) -> impl IntoElement {
        let show_artist = !self.layout.has(TrackColumn::Artist);
        ColumnLayout::cell(TrackColumn::Title, width)
            .flex()
            .items_center()
            .gap(px(theme::ART_TEXT_GAP))
            .child(Artwork::small(&self.track))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_style(if self.active {
                                TextStyle::BodyMedium
                            } else {
                                TextStyle::Body
                            })
                            .text_color(theme::ink())
                            .child(SharedString::from(self.track.display_title().to_string())),
                    )
                    .when(show_artist, |text| {
                        text.child(
                            div()
                                .truncate()
                                .text_style(TextStyle::Footnote)
                                .text_color(theme::muted())
                                .child(SharedString::from(self.track.display_artist().to_string())),
                        )
                    }),
            )
    }

    fn text_cell(&self, column: TrackColumn, width: Option<f32>) -> impl IntoElement {
        let text = column.format_as(
            &self.track,
            self.musical_key.as_deref(),
            self.notation,
            self.bpm_range,
        );
        let highlight_cell = self.harmonic_mode != HarmonicMatchMode::Off
            && !self.active
            && ((column == TrackColumn::Bpm && self.bpm_matched)
                || (column == TrackColumn::Key && self.key_matched));
        ColumnLayout::cell(column, width)
            .truncate()
            .text_style(TextStyle::Caption)
            .text_color(if highlight_cell {
                theme::brand()
            } else {
                theme::muted()
            })
            .child(text)
    }

    fn actions_cell(&self) -> Option<impl IntoElement> {
        let cell = self.layout.actions_cell()?;
        Some(
            cell.flex()
                .items_center()
                .justify_end()
                .gap(px(theme::SPACE_6))
                .text_color(theme::muted())
                .when(self.layout.show_like_button, |cell| {
                    cell.child(
                        FavoriteHeart::new("favorite", self.favorite)
                            .in_list()
                            .on_click(Self::action(
                                &self.list,
                                RowAction::ToggleFavorite(self.track.id.clone()),
                            )),
                    )
                })
                .when(self.layout.show_menu_button, |cell| {
                    cell.child(menu_trigger(self.list.clone(), self.menu.clone()))
                }),
        )
    }
}

impl RenderOnce for TrackRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let track_id = self.track.id.clone();
        let index = self.index;
        let list = self.list.clone();
        let menu_list = self.list.clone();
        let menu_state = self.menu.clone();
        let cells = self.layout.columns.clone();
        let dragged = DraggedTracks::new(self.drag_ids.clone(), self.track.display_title());
        let reorder_list = self.reorderable.then(|| self.list.clone());
        let full_match = !self.active
            && self.harmonic_mode != HarmonicMatchMode::Off
            && self.harmonic_match == MatchStrength::Full;
        let dim_non_match = !self.active
            && !self.selected
            && self.harmonic_mode == HarmonicMatchMode::Highlight
            && self.harmonic_match == MatchStrength::None;
        let row = div()
            .id(SharedString::from(format!("track-{}", self.track.id)))
            .relative()
            .w_full()
            .flex()
            .items_center()
            .gap(px(CELL_GAP))
            .h(px(theme::ROW_TRACK))
            .px(px(theme::ROW_INSET))
            .rounded(px(theme::RADIUS_SM))
            .when(dim_non_match, |row| row.opacity(0.55))
            .when(self.selected, |row| row.bg(theme::wash_tint()))
            .when(!self.selected, |row| {
                crate::window::native_layers::row_hover(
                    row,
                    crate::window::native_layers::HoverScope::TrackList,
                )
            })
            .when(full_match, |row| {
                row.child(
                    div()
                        .absolute()
                        .left(px(2.0))
                        .top(px(14.0))
                        .bottom(px(14.0))
                        .w(px(2.5))
                        .rounded_full()
                        .bg(theme::brand()),
                )
            })
            .child(self.index_cell(window, cx))
            .children(cells.iter().map(|(column, width)| {
                if *column == TrackColumn::Title {
                    self.title_cell(*width).into_any_element()
                } else {
                    self.text_cell(*column, *width).into_any_element()
                }
            }))
            .children(self.actions_cell())
            .when_some(reorder_list, |row, list| {
                let id = self.track.id.clone();
                row.on_drag_move(reorder::on_move(id.clone(), list.clone()))
                    .on_drop(reorder::on_drop(id, list))
            })
            .children(self.drop_edge.map(|edge| drop_line(edge, theme::ROW_INSET)))
            .on_drag(dragged, |dragged, grab, _, cx| {
                cx.new(|_| DragPill::new(Icon::ListMusic, dragged.label.clone(), grab))
            })
            .on_click(move |event, _, cx| {
                let modifiers = event.modifiers();
                let double = event.click_count() >= 2;
                let id = track_id.clone();
                list.update(cx, |list, cx| {
                    if double {
                        list.double_click(id, cx);
                    } else {
                        list.select(
                            index,
                            &id,
                            modifiers.platform || modifiers.control,
                            modifiers.shift,
                            cx,
                        );
                    }
                });
            });
        // 2 px between rows, so neighbouring selections read as separate rows.
        div().pb(px(theme::SPACE_1)).child(row).on_mouse_down(
            MouseButton::Right,
            move |event, window, cx| {
                let (list, state) = (menu_list.clone(), menu_state.clone());
                menu::open(
                    menu_owner(&state),
                    Placement::Pointer(event.position),
                    MenuMotion::None,
                    move |cx| row_menu::spec(&list, &state, cx),
                    window,
                    cx,
                );
            },
        )
    }
}

fn menu_owner(state: &RowMenuState) -> SharedString {
    SharedString::from(format!("track-menu-{}", state.track_id))
}

/// The "…" button (`grid size-[18px] text-muted-foreground hover:text-foreground`): the menu
/// opens with its right edge on the button's, 8 px below it.
fn menu_trigger(list: Entity<TrackList>, state: RowMenuState) -> impl IntoElement {
    let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let probe = bounds.clone();
    let group = SharedString::from(format!("row-menu-{}", state.track_id));
    let mut trigger = div()
        .id("row-menu")
        .relative()
        .flex()
        .size(px(MENU_TRIGGER))
        .rounded(px(theme::RADIUS_XS))
        .items_center()
        .justify_center();
    if crate::window::native_layers::SUPPORTED {
        trigger = crate::window::native_layers::control_hover(
            trigger,
            crate::window::native_layers::HoverScope::TrackList,
            theme::RADIUS_XS,
        )
        .child(icon(Icon::Ellipsis, 18.0, theme::muted()));
    } else {
        trigger = trigger.group(group.clone()).child(
            icon(Icon::Ellipsis, 18.0, theme::muted())
                .group_hover(group, |style| style.text_color(theme::ink())),
        );
    }
    div()
        .on_children_prepainted(move |children, _, _| {
            if let Some(child) = children.first() {
                probe.set(*child);
            }
        })
        .child(trigger.on_click(move |_, window, cx| {
            cx.stop_propagation();
            let (list, state) = (list.clone(), state.clone());
            let placement = Placement::Below {
                trigger: bounds.get(),
                align: Align::Right,
                gap: 8.0,
            };
            menu::toggle(
                menu_owner(&state),
                placement,
                MenuMotion::None,
                move |cx| row_menu::spec(&list, &state, cx),
                window,
                cx,
            );
        }))
}

/// Long enough for the slower of the swap's parts to finish.
const SWAP_LENGTH: f64 = 0.6;

fn swap_layer(content: AnyElement, bars: bool, swap: u64, entering: bool, cx: &App) -> AnyElement {
    let layer = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .child(content);
    let id = |name: &'static str| ElementId::NamedInteger(name.into(), swap);
    let fade = motion::animation(Transition::duration(0.14));
    match (bars, entering) {
        (true, _) => {
            let slide = Track::movement(Transition::physics(520.0, 36.0, 0.72));
            motion::together(
                layer,
                id(if entering { "bars-in" } else { "bars-out" }),
                vec![slide, Track::fade(Transition::duration(0.14))],
                cx,
                move |layer, index, p| match (index, entering) {
                    (0, true) => layer.left(px(-SWAP_SLIDE * (1.0 - p))),
                    (0, false) => layer.left(px(SWAP_SLIDE * p)),
                    (_, true) => layer.opacity(p),
                    (_, false) => layer.opacity(1.0 - p),
                },
            )
            .into_any_element()
        }
        (false, _) => layer
            .with_animation(
                id(if entering { "number-in" } else { "number-out" }),
                fade,
                move |layer, p| layer.opacity(if entering { p } else { 1.0 - p }),
            )
            .into_any_element(),
    }
}
