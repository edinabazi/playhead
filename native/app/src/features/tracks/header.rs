//! The column header row (`TrackListHeader.tsx`): restore-order `#`, sortable labels and the
//! visible-columns menu (also on right-click).

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::{
    div, prelude::*, px, Anchor, App, Entity, FontWeight, IntoElement, RenderOnce, SharedString,
    Styled, Window,
};
use playhead_model::settings::{SortDirection, TrackListSettings};
use playhead_model::track_list::{self, TrackColumn};

use super::layout::{ColumnLayout, CELL_GAP, INDEX_WIDTH};
use super::resize;
use super::track_list::TrackList;
use crate::theme;
use crate::widgets::icon::{icon, Icon};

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

fn columns_menu(
    menu: PopupMenu,
    list: &Entity<TrackList>,
    settings: &TrackListSettings,
) -> PopupMenu {
    let visible = track_list::visible_columns(settings);
    let mut menu = menu.label(format!("Show columns · {} visible", visible.len()));
    for column in TrackColumn::ALL {
        menu = menu.item(
            PopupMenuItem::new(column.label())
                .checked(visible.contains(&column))
                .disabled(column == TrackColumn::Title)
                .on_click(run(list, HeaderAction::ToggleColumn(column))),
        );
    }
    menu = menu.separator();
    if settings.sort.is_some() {
        menu = menu
            .item(PopupMenuItem::new("Reset sort").on_click(run(list, HeaderAction::ClearSort)));
    }
    menu.item(PopupMenuItem::new("Reset columns").on_click(run(list, HeaderAction::ResetColumns)))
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
                    .h(px(28.0))
                    .items_center()
                    .gap(px(4.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .when(column.numeric(), |button| button.justify_end())
                    .when(direction.is_some(), |button| {
                        button.text_color(theme::foreground())
                    })
                    .hover(|style| style.text_color(theme::foreground()))
                    .child(div().truncate().child(column.label()))
                    .child(
                        div()
                            .flex_none()
                            .when(direction.is_none(), |arrow| {
                                arrow.opacity(0.0).group_hover(group, |s| s.opacity(0.6))
                            })
                            .child(icon(
                                arrow,
                                12.0,
                                if direction.is_some() {
                                    theme::primary()
                                } else {
                                    theme::text_secondary()
                                },
                            )),
                    )
                    .on_click(run(&self.list, HeaderAction::Sort(column))),
            )
    }
}

impl RenderOnce for TrackListHeader {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (menu_list, menu_settings) = (self.list.clone(), self.settings.clone());
        let (context_list, context_settings) = (self.list.clone(), self.settings.clone());
        let columns = self.layout.columns.clone();
        div()
            .flex()
            .flex_none()
            .h(px(36.0))
            .mr(px(8.0))
            .items_center()
            .gap(px(CELL_GAP))
            .px(px(10.0))
            .border_b_1()
            .border_color(theme::white(0.08))
            .text_size(px(theme::TEXT_XS))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::text_secondary())
            .child(
                div()
                    .id("restore-order")
                    .flex()
                    .flex_none()
                    .w(px(INDEX_WIDTH))
                    .h(px(28.0))
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon(Icon::Hash, 12.0, theme::text_secondary()))
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new("Restore source order")
                            .build(window, cx)
                    })
                    .on_click(run(&self.list, HeaderAction::ClearSort)),
            )
            .children(
                columns
                    .iter()
                    .map(|(column, width)| self.column(*column, *width)),
            )
            .child(
                self.layout.actions_cell().flex().justify_end().child(
                    Button::new("columns-menu")
                        .ghost()
                        .compact()
                        .tooltip("Columns")
                        .child(icon(Icon::Columns3, 16.0, theme::text_secondary()))
                        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                            columns_menu(menu, &menu_list, &menu_settings)
                        }),
                ),
            )
            .context_menu(move |menu, _, _| columns_menu(menu, &context_list, &context_settings))
    }
}
