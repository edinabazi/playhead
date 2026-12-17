//! The column head: restore-order `#`, sortable labels and the visible-columns menu (also on
//! right-click). 32 px of muted captions over a hairline.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, App, Bounds, Div, Entity, IntoElement, MouseButton, Pixels, RenderOnce,
    SharedString, Styled, Window,
};
use playhead_model::harmonic::{HarmonicMatchMode, HarmonicTarget};
use playhead_model::settings::{SortDirection, TrackListSettings};
use playhead_model::track_list::{self, TrackColumn};

use super::layout::{
    ColumnLayout, CELL_GAP, COLUMNS_BLEED, COLUMNS_BUTTON, HEADER_TOOLS, INDEX_WIDTH,
};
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
    ToggleLikeButton,
    ToggleMenuButton,
    ResetColumns,
    CycleHarmonicMatch,
}

#[derive(IntoElement)]
pub struct TrackListHeader {
    pub layout: Rc<ColumnLayout>,
    pub settings: TrackListSettings,
    pub harmonic_mode: HarmonicMatchMode,
    pub harmonic_target: Option<HarmonicTarget>,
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
    menu = menu
        .separator()
        .label("Row buttons", None)
        .item(
            action(list, Icon::Heart, "Like", HeaderAction::ToggleLikeButton)
                .checked(settings.show_like_button)
                .keep_open(),
        )
        .item(
            action(
                list,
                Icon::Ellipsis,
                "More options",
                HeaderAction::ToggleMenuButton,
            )
            .checked(settings.show_menu_button)
            .keep_open(),
        )
        .separator();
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
    fn column(&self, column: TrackColumn, width: Option<f32>) -> Div {
        let direction = track_list::sort_direction(&self.settings, column);
        let arrow = match direction {
            Some(SortDirection::Asc) => Icon::ArrowUp,
            Some(SortDirection::Desc) => Icon::ArrowDown,
            None => Icon::ArrowUpDown,
        };
        let group = SharedString::from(format!("sort-{}", column.id()));
        let use_native = crate::window::native_layers::SUPPORTED;
        let mut cell_button = div()
            .id(group.clone())
            .relative()
            .flex()
            .h(px(theme::ROW_HEAD))
            .items_center()
            .gap(px(theme::SPACE_2))
            .rounded(px(theme::RADIUS_XS))
            .when(direction.is_some(), |button| {
                button.text_color(theme::ink())
            });
        if use_native {
            cell_button = crate::window::native_layers::control_hover(
                cell_button,
                crate::window::native_layers::HoverScope::TrackList,
                theme::RADIUS_XS,
            );
        } else {
            cell_button = cell_button
                .group(group.clone())
                .hover(|style| style.text_color(theme::ink()));
        }
        let inset = self.layout.header_inset(column);
        self.layout
            .cell(column, width)
            .relative()
            .pr(px(inset))
            .on_drag_move(resize::on_move(column, inset, &self.list))
            .child(resize::handle(column, inset, &self.list))
            .child(
                cell_button
                    .child(div().truncate().child(column.label()))
                    .child(
                        div()
                            .flex_none()
                            .when(direction.is_none(), |arrow| {
                                if use_native {
                                    arrow.opacity(0.0)
                                } else {
                                    arrow
                                        .opacity(0.0)
                                        .group_hover(group, |s| s.opacity(HINT_OPACITY))
                                }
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
        let (context_list, context_trigger) = (self.list.clone(), trigger.clone());
        let open = menu::is_open(MENU, cx);
        let columns = &self.layout.columns;
        let (menu_list, menu_trigger) = (self.list.clone(), trigger.clone());
        // Anchor the tools to the header, independent of the buttons in the rows below.
        let controls = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-COLUMNS_BLEED))
            .flex()
            .items_center()
            .gap(px(theme::SPACE_1))
            .child(
                harmonic_match_button(self.harmonic_mode, self.harmonic_target.as_ref())
                    .on_click(run(&self.list, HeaderAction::CycleHarmonicMatch)),
            )
            .child(
                div()
                    .on_children_prepainted(move |children, _, _| {
                        if let Some(button) = children.first() {
                            trigger.set(*button);
                        }
                    })
                    .child(columns_button(open).on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        open_columns_menu(&menu_list, menu_trigger.get(), true, window, cx);
                    })),
            );
        div()
            .relative()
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
                    .relative()
                    .flex()
                    .flex_none()
                    .w(px(INDEX_WIDTH))
                    .h(px(theme::ROW_HEAD))
                    .rounded(px(theme::RADIUS_XS))
                    .items_center()
                    .text_color(theme::muted())
                    .map(|b| {
                        if crate::window::native_layers::SUPPORTED {
                            crate::window::native_layers::control_hover(
                                b,
                                crate::window::native_layers::HoverScope::TrackList,
                                theme::RADIUS_XS,
                            )
                        } else {
                            b.hover(|s| s.text_color(theme::ink()))
                        }
                    })
                    .child(icon(Icon::Hash, 12.0, theme::muted()))
                    .on_click(run(&self.list, HeaderAction::ClearSort))
                    .map(|button| tooltip_fixed(button, "Restore source order", Side::Top, 8.0)),
            )
            // Lay out the captions at row width, but clip overflow before the pinned tools
            // if the selected columns cannot fit even at their minimum widths.
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .mr(px(HEADER_TOOLS))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .mr(px(-HEADER_TOOLS))
                            .items_center()
                            .gap(px(CELL_GAP))
                            .children(
                                columns
                                    .iter()
                                    .map(|(column, width)| self.column(*column, *width)),
                            )
                            .children(self.layout.actions_cell()),
                    ),
            )
            .child(controls)
            // Right-click opens the same menu at the button (`onContextMenu`).
            .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                open_columns_menu(&context_list, context_trigger.get(), false, window, cx);
            })
    }
}

/// `!h-7 !w-7`.
fn columns_button(open: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let tooltip = (!open).then(|| SharedString::from("Choose columns"));
    if crate::window::native_layers::SUPPORTED {
        let color = if open { theme::ink() } else { theme::muted() };
        let button = crate::window::no_drag(div())
            .id("columns-menu")
            .relative()
            .flex()
            .flex_none()
            .size(px(COLUMNS_BUTTON))
            .items_center()
            .justify_center()
            .rounded(px(theme::RADIUS_SM))
            .when(open, |button| button.bg(theme::wash_tint()))
            .map(|button| {
                crate::window::native_layers::control_hover(
                    button,
                    crate::window::native_layers::HoverScope::TrackList,
                    theme::RADIUS_SM,
                )
            })
            .child(crate::widgets::icon::icon_stroke(
                Icon::Columns3,
                ghost_button::ICON,
                color,
                theme::ICON_STROKE,
            ));
        return match tooltip {
            Some(text) => tooltip_fixed(button, text, Side::Top, 8.0),
            None => button,
        };
    }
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

fn harmonic_match_button(
    mode: HarmonicMatchMode,
    target: Option<&HarmonicTarget>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let target_label = target.map(HarmonicTarget::summary);
    let tooltip: SharedString = match (mode, target_label.as_deref()) {
        (HarmonicMatchMode::Off, Some(summary)) => {
            format!("Match {summary} (±6%) — click to highlight").into()
        }
        (HarmonicMatchMode::Off, None) => {
            "Harmonic & BPM match — play a track with BPM or key".into()
        }
        (HarmonicMatchMode::Highlight, Some(summary)) => {
            format!("Highlighting {summary} (±6%) — click to filter").into()
        }
        (HarmonicMatchMode::Highlight, None) => {
            "Highlighting harmonic matches — play a track with BPM or key".into()
        }
        (HarmonicMatchMode::Filter, Some(summary)) => {
            format!("Filtering to {summary} (±6%) — click to show all").into()
        }
        (HarmonicMatchMode::Filter, None) => {
            "Filtering harmonic matches — click to show all".into()
        }
    };
    let (bg, icon_color, glyph) = match mode {
        HarmonicMatchMode::Off => (
            theme::alpha(theme::ink(), 0.0),
            theme::muted(),
            Icon::AudioWaveform,
        ),
        HarmonicMatchMode::Highlight => (theme::wash_tint(), theme::brand(), Icon::AudioWaveform),
        HarmonicMatchMode::Filter => (theme::brand(), theme::on_brand(), Icon::ListFilter),
    };
    let button = div()
        .id("harmonic-match-toggle")
        .relative()
        .flex()
        .flex_none()
        .size(px(COLUMNS_BUTTON))
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .bg(bg)
        .map(|b| {
            if crate::window::native_layers::SUPPORTED {
                if mode == HarmonicMatchMode::Filter {
                    b
                } else {
                    crate::window::native_layers::control_hover(
                        b,
                        crate::window::native_layers::HoverScope::TrackList,
                        theme::RADIUS_FULL,
                    )
                }
            } else {
                b.when(mode == HarmonicMatchMode::Off, |b| {
                    b.hover(|s| s.bg(theme::hover_tint()))
                })
                .when(mode == HarmonicMatchMode::Highlight, |b| {
                    b.hover(|s| s.bg(theme::wash()))
                })
            }
        })
        .child(icon(glyph, 14.0, icon_color));
    tooltip_fixed(button, tooltip, Side::Top, 8.0)
}
