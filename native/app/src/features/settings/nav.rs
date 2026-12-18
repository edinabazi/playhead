//! The Settings sidebar: the title, the search field, the categories with one travelling pill,
//! and the version at the foot.

use gpui_kit::{
    div, prelude::*, px, Context, FontWeight, IntoElement, MouseButton, ParentElement, Styled,
    Window,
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
    let reduced = motion::reduced(cx) || this.instant_switch;
    let probe = this
        .pill
        .probe_native(crate::window::native_layers::PillSlot::Settings, !reduced);
    let items = SettingsCategory::ALL.map(|category| {
        let active = category == this.category && !searching;
        let ink = if active { theme::ink() } else { theme::muted() };
        // Non-stateful `div()` with `on_mouse_down` + `prevent_default()` avoids GPUI's
        // Stateful active-state `window.refresh()` on MouseDown/MouseUp, which otherwise
        // invalidates cached `TrackList` and `Sidebar` views behind the Settings modal.
        div()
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
            .when(!active, |item| {
                crate::window::native_layers::row_hover(
                    item,
                    crate::window::native_layers::HoverScope::Settings,
                )
            })
            .child(icon(category_icon(category), 16.0, ink))
            .child(category.label())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.select_category(category, window, cx);
                }),
            )
    });
    let pill = this.pill.render_or_native(
        crate::window::native_layers::PillSlot::Settings,
        !searching && !this.previewing(),
        motion::now(),
        window,
        cx,
        reduced,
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
                .child(crate::window::native_layers::begin_hover_scope(
                    crate::window::native_layers::HoverScope::Settings,
                ))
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
