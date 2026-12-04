//! The column head: restore-order `#`, sortable labels and the visible-columns menu (also on
//! right-click). 32 px of muted captions over a hairline.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, App, Bounds, Entity, IntoElement, MouseButton, Pixels, RenderOnce,
    SharedString, Styled, Window,
};
use playhead_model::settings::{SortDirection, TrackListSettings};
use playhead_model::track_list::{self, TrackColumn};

use super::layout::{ColumnLayout, CELL_GAP, INDEX_WIDTH};
use super::resize;
use super::track_list::TrackList;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::ghost_button::{self, ghost_icon_button};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::menu::{self, MenuItem, MenuMotion, MenuSpec, Placement};
use crate::widgets::tooltip::{tooltip_fixed, Side};

/// An unsorted column's arrow, shown faintly while its head is hovered.
const HINT_OPACITY: f32 = 0.6;

#[derive(Clone, Debug)]
pub enum HeaderAction {
    Sort(TrackColumn),
    ClearSort,
    ToggleColumn(TrackColumn),
    ResetColumns,
}

#[derive(IntoElement)]
pub struct TrackListHeader {
    pub layout: Rc<ColumnLayout>,
    pub settings: TrackListSettings,
    pub list: Entity<TrackList>,
}

fn run(
    list: &Entity<TrackList>,
    action: HeaderAction,
) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let list = list.clone();
    move |_, _, cx| list.update(cx, |list, cx| list.header(action.clone(), cx))
}

const MENU: &str = "columns-menu";

/// `columnIcons`.
fn column_icon(column: TrackColumn) -> Icon {
    match column {
        TrackColumn::Title => Icon::Music,
        TrackColumn::Artist => Icon::User,
        TrackColumn::Album => Icon::SquareLibrary,
        TrackColumn::AlbumArtist => Icon::Users,
        TrackColumn::Genre => Icon::Tag,
        TrackColumn::Disc => Icon::Disc3,
        TrackColumn::Year => Icon::CalendarDays,
        TrackColumn::Composer => Icon::Pencil,
        TrackColumn::Bpm => Icon::Gauge,
        TrackColumn::Key => Icon::AudioWaveform,
        TrackColumn::Duration => Icon::Clock,
    }
}

fn action(list: &Entity<TrackList>, icon: Icon, label: &str, action: HeaderAction) -> MenuItem {
    let list = list.clone();
    MenuItem::new(icon, label.to_string())
        .on_select(move |_, cx| list.update(cx, |list, cx| list.header(action.clone(), cx)))
}

/// `TrackListColumnMenu`: checkboxes that keep the menu open, then the resets. Read live, so
/// checks draw in and out as columns are toggled.
fn columns_menu(list: &Entity<TrackList>, cx: &App) -> MenuSpec {
    let settings = &list
        .read(cx)
        .library
        .read(cx)
        .shell()
        .settings
        .session
        .track_list;
    let visible = track_list::visible_columns(settings);
    let mut menu = MenuSpec::new(248.0).label(
        "Show columns",
        Some(format!("{} visible", visible.len()).into()),
    );
    for column in TrackColumn::ALL {
        menu = menu.item(
            action(
                list,
                column_icon(column),
                column.label(),
                HeaderAction::ToggleColumn(column),
            )
            .checked(visible.contains(&column))
            .disabled(column == TrackColumn::Title)
            .keep_open(),
        );
    }
    menu = menu.separator();
    if settings.sort.is_some() {
        menu = menu.item(action(
            list,
            Icon::ListMusic,
            "Reset sort",
            HeaderAction::ClearSort,
        ));
    }
    menu.item(
        action(
            list,
            Icon::RotateCcw,
            "Reset columns",
            HeaderAction::ResetColumns,
        )
        .keep_open(),
    )
}

fn open_columns_menu(
    list: &Entity<TrackList>,
    trigger: Bounds<Pixels>,
    toggle: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let list = list.clone();
    let build = move |cx: &App| columns_menu(&list, cx);
    let placement = Placement::Columns { trigger };
    if toggle {
        menu::toggle(MENU, placement, MenuMotion::Columns, build, window, cx);
    } else {
        menu::open(MENU, placement, MenuMotion::Columns, build, window, cx);
    }
}

impl TrackListHeader {
    fn column(&self, column: TrackColumn, width: Option<f32>) -> impl IntoElement {
        let direction = track_list::sort_direction(&self.settings, column);
        let arrow = match direction {
            Some(SortDirection::Asc) => Icon::ArrowUp,
            Some(SortDirection::Desc) => Icon::ArrowDown,
            None => Icon::ArrowUpDown,
        };
        let group = SharedString::from(format!("sort-{}", column.id()));
        ColumnLayout::cell(column, width)
            .relative()
            .on_drag_move(resize::on_move(column, &self.list))
            .child(resize::handle(column, &self.list))
            .child(
                div()
                    .id(group.clone())
                    .group(group.clone())
                    .flex()
                    .h(px(theme::ROW_HEAD))
                    .items_center()
                    .gap(px(theme::SPACE_2))
                    .when(column.numeric(), |button| button.justify_end())
                    .when(direction.is_some(), |button| {
                        button.text_color(theme::ink())
                    })
                    .hover(|style| style.text_color(theme::ink()))
                    .child(div().truncate().child(column.label()))
                    .child(
                        div()
                            .flex_none()
                            .when(direction.is_none(), |arrow| {
                                arrow
                                    .opacity(0.0)
                                    .group_hover(group, |s| s.opacity(HINT_OPACITY))
                            })
                            .child(icon(
                                arrow,
                                12.0,
                                if direction.is_some() {
                                    theme::ink()
                                } else {
                                    theme::muted()
                                },
                            )),
                    )
                    .on_click(run(&self.list, HeaderAction::Sort(column))),
            )
    }
}

impl RenderOnce for TrackListHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let trigger = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let (menu_list, menu_trigger) = (self.list.clone(), trigger.clone());
        let (context_list, context_trigger) = (self.list.clone(), trigger.clone());
        let open = menu::is_open(MENU, cx);
        let columns = self.layout.columns.clone();
        div()
            .flex()
            .flex_none()
            .h(px(theme::ROW_HEAD))
            .items_center()
            .gap(px(CELL_GAP))
            .border_b_1()
            .border_color(theme::hairline())
            .text_style(TextStyle::Caption)
            .text_color(theme::muted())
            .child(
                div()
                    .id("restore-order")
                    .flex()
                    .flex_none()
                    .w(px(INDEX_WIDTH))
                    .h(px(theme::ROW_HEAD))
                    .items_center()
                    .text_color(theme::muted())
                    .hover(|s| s.text_color(theme::ink()))
                    .child(icon(Icon::Hash, 12.0, theme::muted()))
                    .on_click(run(&self.list, HeaderAction::ClearSort))
                    .map(|button| tooltip_fixed(button, "Restore source order", Side::Top, 8.0)),
            )
            .children(
                columns
                    .iter()
                    .map(|(column, width)| self.column(*column, *width)),
            )
            .child(
                self.layout
                    .actions_cell()
                    .flex()
                    .justify_end()
                    .on_children_prepainted(move |children, _, _| {
                        if let Some(button) = children.first() {
                            trigger.set(*button);
                        }
                    })
                    .child(columns_button(open).mr(px(-COLUMNS_BLEED)).on_click(
                        move |_, window, cx| {
                            cx.stop_propagation();
                            open_columns_menu(&menu_list, menu_trigger.get(), true, window, cx);
                        },
                    )),
            )
            // Right-click opens the same menu at the button (`onContextMenu`).
            .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                open_columns_menu(&context_list, context_trigger.get(), false, window, cx);
            })
    }
}

/// A 28 px ghost button.
const COLUMNS_BUTTON: f32 = 28.0;
/// How far the button reaches past the column, so its glyph sits on the column's edge.
const COLUMNS_BLEED: f32 = (COLUMNS_BUTTON - ghost_button::ICON) / 2.0;

/// `!h-7 !w-7`.
fn columns_button(open: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let tooltip = (!open).then(|| SharedString::from("Choose columns"));
    ghost_icon_button(
        "columns-menu",
        Icon::Columns3,
        COLUMNS_BUTTON,
        theme::ICON_STROKE,
        open,
        false,
        tooltip,
    )
}
