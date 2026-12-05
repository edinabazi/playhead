//! The equalizer's preset menu: a ringed button naming the preset (or the imported AutoEQ
//! profile) that opens the presets, then Import AutoEQ and saving the curve for this output.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, App, Bounds, Context, FontWeight, IntoElement, ParentElement, Pixels,
    SharedString, Styled,
};
use playhead_model::audio::equalizer::{self, PRESETS};
use playhead_model::settings::EqualizerSettings;

use super::SoundPanel;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::menu::{self, Align, MenuItem, MenuMotion, MenuSpec, Placement};

const MENU_WIDTH: f32 = 236.0;
const TRIGGER_HEIGHT: f32 = 28.0;
const TRIGGER_MAX_WIDTH: f32 = 168.0;
const CHEVRON: f32 = 12.0;
/// Longer output names are cut in the menu.
const DEVICE_CHARS: usize = 22;

/// What the button says: the AutoEQ profile's name, or the preset's.
fn preset_name(settings: &EqualizerSettings) -> SharedString {
    if settings.preset == "autoeq" {
        if let Some(name) = settings.profile_name.as_deref() {
            return name.to_string().into();
        }
    }
    PRESETS
        .iter()
        .find(|(id, _)| *id == settings.preset)
        .map_or("Custom", |(_, label)| *label)
        .into()
}

fn shorten(name: &str) -> String {
    if name.chars().count() > DEVICE_CHARS {
        format!(
            "{}…",
            name.chars().take(DEVICE_CHARS - 1).collect::<String>()
        )
    } else {
        name.to_string()
    }
}

impl SoundPanel {
    pub(super) fn preset_menu(
        &self,
        settings: &EqualizerSettings,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let panel = cx.entity().downgrade();
        let device = self.playback.read(cx).active_output_device_key();
        let saved_for_device = settings.device_profiles.contains_key(&device);
        let current = settings.preset.clone();
        let profile = settings
            .profile_name
            .clone()
            .filter(|_| settings.preset == "autoeq");
        let trigger = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let probe = trigger.clone();
        let build = move |_: &App| {
            let pick = |id: &'static str| {
                let panel = panel.clone();
                move |_: &mut gpui_kit::Window, cx: &mut App| {
                    panel
                        .update(cx, |this, cx| {
                            this.selected_band = 0;
                            this.edit(cx, |eq| {
                                equalizer::select_preset(eq, id);
                                eq.enabled = true;
                            })
                        })
                        .ok();
                }
            };
            let mut spec = MenuSpec::new(MENU_WIDTH).items(PRESETS.iter().map(|(id, label)| {
                MenuItem::text(*label)
                    .checked(current == *id)
                    .on_select(pick(id))
            }));
            if let Some(name) = profile.clone() {
                spec = spec.item(MenuItem::text(name).checked(true));
            }
            let import = panel.clone();
            let save = panel.clone();
            let device_label = if saved_for_device {
                format!("Update “{}”", shorten(&device))
            } else {
                format!("Save for “{}”", shorten(&device))
            };
            spec.separator()
                .item(
                    MenuItem::new(Icon::FolderOpen, "Import AutoEQ profile…").on_select(
                        move |_, cx| {
                            import.update(cx, |this, cx| this.import_autoeq(cx)).ok();
                        },
                    ),
                )
                .item(
                    MenuItem::new(Icon::Volume2, device_label).on_select(move |_, cx| {
                        save.update(cx, |this, cx| this.save_for_active_device(cx))
                            .ok();
                    }),
                )
        };
        div()
            .on_children_prepainted(move |children, _, _| {
                if let Some(button) = children.first() {
                    probe.set(*button);
                }
            })
            .child(
                div()
                    .id("eq-preset")
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_2))
                    .max_w(px(TRIGGER_MAX_WIDTH))
                    .h(px(TRIGGER_HEIGHT))
                    .pl(px(theme::SPACE_4))
                    .pr(px(theme::SPACE_3))
                    .rounded(px(theme::RADIUS_SM))
                    .border_1()
                    .border_color(theme::hairline())
                    .hover(|button| button.border_color(theme::line_strong()))
                    .cursor_pointer()
                    .text_style(TextStyle::Footnote)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::ink())
                    .child(div().min_w_0().truncate().child(preset_name(settings)))
                    .child(icon(Icon::ChevronDown, CHEVRON, theme::muted()))
                    .on_click(move |_, window, cx| {
                        let bounds = trigger.get();
                        let placement = Placement::Below {
                            trigger: bounds,
                            align: Align::Right,
                            gap: theme::SPACE_2,
                        };
                        menu::toggle(
                            SharedString::from("eq-preset-menu"),
                            placement,
                            MenuMotion::None,
                            build.clone(),
                            window,
                            cx,
                        );
                    }),
            )
    }
}
