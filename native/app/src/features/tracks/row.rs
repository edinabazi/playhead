//! One 56 px track row (`TrackListRow.tsx`): index or playing bars, the columns, the heart and the
//! "…" menu.

use std::rc::Rc;

use std::cell::Cell;

use gpui_kit::{
    div, prelude::*, px, AnimationExt, AnyElement, App, Bounds, ClickEvent, ElementId, Entity,
    FontWeight, IntoElement, MouseButton, Pixels, RenderOnce, SharedString, Styled, Window,
};
use playhead_model::list::DropEdge;
use playhead_model::motion::Transition;
use playhead_model::records::LibraryTrack;
use playhead_model::track_list::TrackColumn;

use super::drag::DraggedTracks;
use super::layout::{ColumnLayout, CELL_GAP, INDEX_WIDTH};
use super::reorder;
use super::row_menu::{self, RowMenuState};
use super::track_list::{RowAction, TrackList};
use crate::theme;
use crate::widgets::artwork::Artwork;
use crate::widgets::drag_pill::DragPill;
use crate::widgets::drop_line::drop_line;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::menu::{self, Align, MenuMotion, Placement};
use crate::widgets::motion;
use crate::widgets::now_playing::NowPlayingBars;

#[derive(IntoElement)]
pub struct TrackRow {
    pub index: usize,
    /// The rows of an unsorted playlist take dropped tracks to reorder it.
    pub reorderable: bool,
    pub drop_edge: Option<DropEdge>,
    pub track: LibraryTrack,
    pub layout: Rc<ColumnLayout>,
    pub musical_key: Option<String>,
    pub active: bool,
    pub playing: bool,
    /// The list's last play/pause flip, which this row animates if it is the active one.
    pub play_swap: Option<(u64, f64)>,
    /// Where the playing bars are in their motion, or `None` to rest.
    pub bars_time: Option<f64>,
    pub selected: bool,
    pub favorite: bool,
    pub list: Entity<TrackList>,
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

    fn index_cell(&self, cx: &App) -> impl IntoElement {
        let cell = div()
            .relative()
            .flex()
            .flex_none()
            .w(px(INDEX_WIDTH))
            .h(px(16.0))
            .items_center()
            .justify_center()
            .font_family(theme::mono_family())
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::text_secondary());
        let number = (self.index + 1).to_string();
        if !self.active {
            return cell.child(number).into_any_element();
        }
        let content = |bars: bool| -> AnyElement {
            if bars {
                NowPlayingBars::new(self.bars_time).into_any_element()
            } else {
                number.clone().into_any_element()
            }
        };
        // `TrackListRow.tsx`: inside the active row the number and the bars crossfade when
        // play/pause flips; the bars slide 3 px in from the left and out to the right.
        match self.play_swap {
            Some((swap, at)) if motion::now() - at < SWAP_LENGTH => cell
                .child(swap_layer(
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
                .into_any_element(),
            _ => cell.child(content(self.playing)).into_any_element(),
        }
    }

    fn title_cell(&self, width: Option<f32>) -> impl IntoElement {
        let show_artist = !self.layout.has(TrackColumn::Artist);
        ColumnLayout::cell(TrackColumn::Title, width)
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(Artwork::small(&self.track))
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
                            .text_color(theme::foreground())
                            .child(SharedString::from(self.track.display_title().to_string())),
                    )
                    .when(show_artist, |text| {
                        text.child(
                            div()
                                .mt(px(2.0))
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .line_height(px(13.0 * 1.25))
                                .text_color(theme::text_secondary())
                                .child(SharedString::from(self.track.display_artist().to_string())),
                        )
                    }),
            )
    }

    fn text_cell(&self, column: TrackColumn, width: Option<f32>) -> impl IntoElement {
        let text = column.format(&self.track, self.musical_key.as_deref());
        ColumnLayout::cell(column, width)
            .truncate()
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::text_secondary())
            .when(column.numeric(), |cell| cell.text_right())
            .child(text)
    }

    fn actions_cell(&self) -> impl IntoElement {
        let heart = if self.favorite {
            Icon::HeartFilled
        } else {
            Icon::Heart
        };
        let heart_color = if self.favorite {
            theme::primary()
        } else {
            theme::text_secondary()
        };
        let menu_state = self.menu.clone();
        let menu_list = self.list.clone();
        self.layout
            .actions_cell()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(16.0))
            .text_color(theme::text_secondary())
            .child(
                div()
                    .id("favorite")
                    .flex()
                    .size(px(28.0))
                    .items_center()
                    .justify_center()
                    .child(icon(heart, 18.0, heart_color))
                    .on_click(Self::action(
                        &self.list,
                        RowAction::ToggleFavorite(self.track.id.clone()),
                    )),
            )
            .child(menu_trigger(menu_list, menu_state))
    }
}

impl RenderOnce for TrackRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let track_id = self.track.id.clone();
        let index = self.index;
        let list = self.list.clone();
        let menu_list = self.list.clone();
        let menu_state = self.menu.clone();
        let background = if self.selected {
            Some(theme::white(0.15))
        } else {
            None
        };
        let cells = self.layout.columns.clone();
        let dragged = DraggedTracks::new(self.menu.track_ids.clone(), self.track.display_title());
        let reorder_list = self.reorderable.then(|| self.list.clone());
        let row = div()
            .id(SharedString::from(format!("track-{}", self.track.id)))
            .relative()
            .w_full()
            .flex()
            .items_center()
            .gap(px(CELL_GAP))
            .h(px(theme::TRACK_ROW_HEIGHT))
            .px(px(10.0))
            .rounded(px(16.0))
            .when_some(background, |row, color| row.bg(color))
            .when(!self.selected, |row| {
                row.hover(|style| style.bg(theme::white(0.045)))
            })
            .child(self.index_cell(cx))
            .children(cells.iter().map(|(column, width)| {
                if *column == TrackColumn::Title {
                    self.title_cell(*width).into_any_element()
                } else {
                    self.text_cell(*column, *width).into_any_element()
                }
            }))
            .child(self.actions_cell())
            .when_some(reorder_list, |row, list| {
                let id = self.track.id.clone();
                row.on_drag_move(reorder::on_move(id.clone(), list.clone()))
                    .on_drop(reorder::on_drop(id, list))
            })
            .children(self.drop_edge.map(|edge| drop_line(edge, 10.0)))
            .on_drag(dragged, |dragged, grab, _, cx| {
                cx.new(|_| DragPill::new(Icon::ListMusic, dragged.label.clone(), grab))
            })
            .on_click(move |event, _, cx| {
                let modifiers = event.modifiers();
                let double = event.click_count() >= 2;
                let id = track_id.clone();
                list.update(cx, |list, cx| {
                    if double {
                        list.run(RowAction::Play(id), cx);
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
        div()
            .py(px(0.0))
            .child(row)
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                let (list, state) = (menu_list.clone(), menu_state.clone());
                menu::open(
                    menu_owner(&state),
                    Placement::Pointer(event.position),
                    MenuMotion::None,
                    move |cx| row_menu::spec(&list, &state, cx),
                    window,
                    cx,
                );
            })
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
    div()
        .on_children_prepainted(move |children, _, _| {
            if let Some(child) = children.first() {
                probe.set(*child);
            }
        })
        .child(
            div()
                .id("row-menu")
                .group("row-menu")
                .flex()
                .size(px(18.0))
                .items_center()
                .justify_center()
                .child(
                    icon(Icon::Ellipsis, 18.0, theme::text_secondary())
                        .group_hover("row-menu", |style| style.text_color(theme::foreground())),
                )
                .on_click(move |_, window, cx| {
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
                }),
        )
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
        .justify_center()
        .child(content);
    let id = |name: &'static str| ElementId::NamedInteger(name.into(), swap);
    let fade = motion::animation(Transition::duration(0.14));
    match (bars, entering) {
        (true, _) => {
            let slide = motion::movement(Transition::physics(520.0, 36.0, 0.72), cx);
            layer
                .with_animations(
                    id(if entering { "bars-in" } else { "bars-out" }),
                    vec![slide, fade],
                    move |layer, index, p| match (index, entering) {
                        (0, true) => layer.left(px(-3.0 * (1.0 - p))),
                        (0, false) => layer.left(px(3.0 * p)),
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
