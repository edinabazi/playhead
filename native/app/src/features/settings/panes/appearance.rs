//! Appearance: the window (theme, transparency, motion) and the player's buttons. While the
//! transparency slider is held only it shows, so the window behind is seen.

use crate::theme;
use crate::widgets::tooltip::component_tooltip;
use gpui_kit::{div, prelude::*, px, Context, ParentElement, SharedString, Styled, Window};
use playhead_model::records::MarkerColor;
use playhead_model::settings::{AppSettings, PlayerTools, ThemePreference, TooltipDelay};

use super::{choose, position, toggle};
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{row, section, segmented, switch, text, Item, Section};
use crate::features::settings::transparency;

const OPTION_WIDTH: f32 = 60.0;
/// Room for a desktop's name.
const NAMED_OPTION_WIDTH: f32 = 72.0;

pub fn sections(
    this: &mut SettingsDialog,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> Vec<Section> {
    let appearance = this.saved(cx).appearance.clone();
    let previewing = this.previewing();
    let desktop = theme::desktop::name();
    // Still there while it is the chosen one, even when the desktop stopped offering colours.
    let themes = ThemePreference::offered(
        desktop.is_some() || appearance.theme == ThemePreference::Desktop,
    );
    let theme_labels = themes.iter().map(|theme| match (theme, &desktop) {
        (ThemePreference::Desktop, Some(name)) => name.clone(),
        _ => theme.label().into(),
    });
    let theme_description = match &desktop {
        Some(name) => format!("Auto follows your computer. {name} uses your desktop's colors"),
        None => "Auto follows your computer".to_string(),
    };
    let transparency_title = "Transparency";
    let transparency_description = "How much of the desktop shows through";
    let transparency = Item::new(
        transparency_title,
        transparency_description,
        row(
            text(transparency_title, transparency_description)
                .when(previewing, |text| text.opacity(0.0)),
            Some(transparency::slider(this, window, cx)),
        ),
    )
    .also("opacity translucent vibrancy")
    .keeps_while_previewing();
    let mut window_items = vec![segmented(
        "theme",
        "Theme",
        &theme_description,
        theme_labels.collect::<Vec<SharedString>>(),
        position(&themes, &appearance.theme),
        if themes.len() > ThemePreference::OWN.len() {
            NAMED_OPTION_WIDTH
        } else {
            OPTION_WIDTH
        },
        choose(cx, themes.clone(), |s, theme| s.appearance.theme = theme),
    )
    .also("dark light mode desktop colors colours")];
    if cfg!(target_os = "macos") {
        window_items.push(transparency);
    }
    window_items.push(
        switch(
            "reduce-motion",
            "Reduce motion",
            "Short fades instead of movement",
            appearance.reduce_motion,
            toggle(cx, |s, on| s.appearance.reduce_motion = on),
        )
        .also("animation accessibility"),
    );
    window_items.push(
        segmented(
            "tooltip-delay",
            "Tooltip delay",
            "How long to hover before a tooltip appears",
            TooltipDelay::ALL.map(TooltipDelay::label),
            position(&TooltipDelay::ALL, &appearance.tooltip_delay),
            OPTION_WIDTH,
            choose(cx, TooltipDelay::ALL.to_vec(), |s, delay| {
                s.appearance.tooltip_delay = delay
            }),
        )
        .also("hover hints mouse"),
    );
    let tools = appearance.tools;
    let player = vec![
        waveform_colors(appearance.waveform_color, cx),
        tool(
            "tool-lyrics",
            "Lyrics",
            "A Lyrics button in the player",
            tools.lyrics,
            |t, on| t.lyrics = on,
            cx,
        ),
        tool(
            "tool-equalizer",
            "Sound panel",
            "Equaliser, boost and speed. Off leaves the sound untouched",
            tools.equalizer,
            |t, on| t.equalizer = on,
            cx,
        )
        .also("eq equalizer"),
        tool(
            "tool-levels",
            "Level meters",
            "A Levels button in the player",
            tools.level_meters,
            |t, on| t.level_meters = on,
            cx,
        )
        .also("vu meter"),
    ];
    // The OS sets the corner radius. Preserve the stored value for 0.4 libraries.
    vec![section("Window", window_items), section("Player", player)]
}

fn waveform_colors(current: Option<MarkerColor>, cx: &mut Context<SettingsDialog>) -> Item {
    let colors = std::iter::once(None).chain(MarkerColor::ALL.map(Some));
    let swatches = div()
        .flex()
        .items_center()
        .gap(px(theme::SPACE_1))
        .children(colors.enumerate().map(|(index, color)| {
            let label = color.map_or_else(|| "Default".to_string(), |c| format!("{c:?}"));
            let entity = cx.entity();
            let swatch = div()
                .id(("waveform-color", index))
                .size(px(24.0))
                .rounded_full()
                .border_2()
                .border_color(if current == color {
                    theme::ink()
                } else {
                    theme::card()
                })
                .p(px(2.0))
                .cursor_pointer()
                .hover(|style| style.bg(theme::wash()))
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .bg(theme::palette::waveform_ink(color)),
                )
                .on_click(move |_, _, cx| {
                    entity.update(cx, |this, cx| {
                        this.set(cx, |s| s.appearance.waveform_color = color)
                    });
                });
            component_tooltip(swatch, label)
        }));
    crate::features::settings::rows::control("Waveform color", "Color of the played bars", swatches)
        .also("colour mini player")
}

/// A switch for one of the player's tools.
fn tool(
    id: &'static str,
    title: &str,
    description: &str,
    on: bool,
    edit: fn(&mut PlayerTools, bool),
    cx: &mut Context<SettingsDialog>,
) -> Item {
    let entity = cx.entity();
    switch(id, title, description, on, move |checked: &bool, _, cx| {
        let checked = *checked;
        entity.update(cx, |this, cx| {
            this.set(cx, |s: &mut AppSettings| {
                edit(&mut s.appearance.tools, checked)
            })
        });
    })
}
