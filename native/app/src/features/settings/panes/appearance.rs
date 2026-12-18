//! Appearance: the window (theme, transparency, motion) and the player's buttons. While the
//! transparency slider is held only it shows, so the window behind is seen.

use gpui_kit::{prelude::*, Context, Window};
use playhead_model::settings::{AppSettings, PlayerTools, ThemePreference, TooltipDelay};

use super::{choose, position, toggle};
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{row, section, segmented, switch, text, Item, Section};
use crate::features::settings::transparency;

const OPTION_WIDTH: f32 = 60.0;

pub fn sections(
    this: &mut SettingsDialog,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> Vec<Section> {
    let appearance = this.saved(cx).appearance.clone();
    let previewing = this.previewing();
    let themes = ThemePreference::ALL.to_vec();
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
        "Auto follows your computer",
        ThemePreference::ALL.map(ThemePreference::label),
        position(&themes, &appearance.theme),
        OPTION_WIDTH,
        choose(cx, themes.clone(), |s, theme| s.appearance.theme = theme),
    )
    .also("dark light mode")];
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
    // No window corners setting: corners are the OS's own on every platform (see "Native over
    // hacks" in docs/gpui-rewrite.md), so the stored radius is kept only for Electron.
    vec![section("Window", window_items), section("Player", player)]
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
