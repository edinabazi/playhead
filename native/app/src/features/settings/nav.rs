//! The Settings sidebar: the title, the search field, the categories with one travelling pill,
//! and the version at the foot.

use gpui_kit::{
    div, prelude::*, px, Context, FontWeight, IntoElement, MouseButton, ParentElement,
    SharedString, Styled, Window,
};
use playhead_model::settings::SettingsCategory;

use super::dialog::SettingsDialog;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::field::Field;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::motion;

const SIDEBAR_WIDTH: f32 = 220.0;

pub fn category_icon(category: SettingsCategory) -> Icon {
    match category {
        SettingsCategory::General => Icon::Settings,
        SettingsCategory::Library => Icon::FolderOpen,
        SettingsCategory::Health => Icon::Activity,
        SettingsCategory::Playback => Icon::Play,
        SettingsCategory::Sound => Icon::Volume2,
        SettingsCategory::Dj => Icon::Disc3,
        SettingsCategory::Appearance => Icon::Palette,
        SettingsCategory::Shortcuts => Icon::Keyboard,
        SettingsCategory::Accounts => Icon::UserRound,
        SettingsCategory::Data => Icon::Shield,
    }
}

pub fn nav(
    this: &mut SettingsDialog,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> impl IntoElement {
    // While searching no category is the page, so the pill rests.
    let searching = !this.query_words(cx).is_empty();
    let probe = this.pill.probe();
    let items = SettingsCategory::ALL.map(|category| {
        let active = category == this.category && !searching;
        let ink = if active { theme::ink() } else { theme::muted() };
        div()
            .id(SharedString::from(category.label()))
            .relative()
            .h(px(theme::ROW_SIDEBAR))
            .px(px(theme::SPACE_4))
            .flex()
            .items_center()
            .gap(px(theme::SPACE_5))
            .rounded(px(theme::RADIUS_SM))
            .text_style(if active {
                TextStyle::BodyMedium
            } else {
                TextStyle::Body
            })
            .text_color(theme::ink())
            .when(active, |item| {
                item.child(probe.row(category.label().into()))
            })
            .when(!active, crate::window::native_layers::row_hover)
            .child(icon(category_icon(category), 16.0, ink))
            .child(category.label())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_category(category, window, cx);
            }))
    });
    let pill = this.pill.render(
        motion::now(),
        window,
        motion::reduced(cx) || this.instant_switch,
    );
    let search = div()
        .px(px(theme::SPACE_1))
        .pb(px(theme::SPACE_5))
        // Clicks in the field keep its focus rather than handing it to the dialog.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(Field::new(&this.query).compact());
    div()
        .w(px(SIDEBAR_WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .bg(theme::frame())
        .rounded_tl(px(theme::RADIUS_LG - 1.0))
        .rounded_bl(px(theme::RADIUS_LG - 1.0))
        .pt(px(theme::SPACE_6))
        .px(px(theme::SPACE_3))
        .pb(px(theme::SPACE_5))
        .when(this.previewing(), |aside| aside.opacity(0.0))
        .child(
            div()
                .px(px(theme::SPACE_4))
                .pb(px(theme::SPACE_5))
                .text_style(TextStyle::Body)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::ink())
                .child("Settings"),
        )
        .child(search)
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(theme::SPACE_1))
                .child(probe.container())
                .children(pill)
                .children(items),
        )
        .child(
            div()
                .mt_auto()
                .px(px(theme::SPACE_4))
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(format!("Playhead {}", env!("CARGO_PKG_VERSION")))
                .child("Designed and built by Edin."),
        )
}
