//! The new listener's last step: one panel per listener type picked, with the few choices that
//! matter for it, then the theme for everyone. The listener types already set these; this is
//! where they can be checked and changed before the first track.

use gpui_kit::{div, px, AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled, Window};
use playhead_model::onboarding::Listener;
use playhead_model::settings::{AppSettings, BpmRange, KeyNotation, ThemePreference};

use super::motion::rise;
use super::{layout, themes, Onboarding};
use crate::widgets::segmented::Segmented;
use crate::widgets::select::select;
use crate::widgets::Switch;

type Edit = fn(&mut AppSettings, bool);

fn switch(
    id: &'static str,
    on: bool,
    edit: Edit,
    cx: &mut Context<Onboarding>,
) -> impl IntoElement {
    Switch::new(id).checked(on).on_change(cx.listener(move |this, on: &bool, _, cx| {
        let on = *on;
        this.set(cx, |settings| edit(settings, on));
    }))
}

fn ears(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let playback = this.stores.playback.read(cx);
    let devices: Vec<String> = playback.output_devices().iter().map(|d| d.name.clone()).collect();
    let selected = playback
        .selected_output_device()
        .and_then(|name| devices.iter().position(|d| d == name))
        .map_or(0, |at| at + 1);
    let options: Vec<SharedString> = std::iter::once("System default".to_string())
        .chain(devices.iter().cloned())
        .map(SharedString::from)
        .collect();
    let store = this.stores.playback.clone();
    let output = select("onboarding-output", options, Some(selected), "System default", move |index, _, cx| {
        let device = index.checked_sub(1).and_then(|at| devices.get(at).cloned());
        store.update(cx, |store, cx| store.select_output_device(device, cx));
    });
    let settings = this.settings(cx).playback.clone();
    let mut rows = vec![layout::row("Output", "Where Playhead plays to", output)];
    if cfg!(target_os = "macos") {
        rows.push(layout::row(
            "Exclusive access",
            "Playhead gets the DAC to itself",
            switch("onboarding-exclusive", settings.exclusive_mode, |s, on| s.playback.exclusive_mode = on, cx),
        ));
        rows.push(layout::row(
            "Match the sample rate",
            "The DAC follows each file's rate",
            switch("onboarding-rate", settings.auto_sample_rate, |s, on| s.playback.auto_sample_rate = on, cx),
        ));
    } else {
        rows.push(layout::row(
            "Level the volume",
            "Off keeps every file as it was mastered",
            switch("onboarding-level-ears", settings.normalize_volume, |s, on| s.playback.normalize_volume = on, cx),
        ));
    }
    layout::panel("For your ears", rows).into_any_element()
}

fn sets(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let dj = this.settings(cx).dj.clone();
    let notations = [KeyNotation::Camelot, KeyNotation::OpenKey, KeyNotation::Musical];
    let notation = Segmented::new("onboarding-notation", 68.0)
        .options(notations.map(KeyNotation::label))
        .selected(notations.iter().position(|n| *n == dj.key_notation).unwrap_or(0))
        .on_change({
            let entity = cx.entity().downgrade();
            move |index, _, cx| {
                let notation = notations[index];
                let _ = entity.update(cx, |this, cx| this.set(cx, |s| s.dj.key_notation = notation));
            }
        });
    let range = Segmented::new("onboarding-bpm", 62.0)
        .options(BpmRange::ALL.map(BpmRange::label))
        .selected(BpmRange::ALL.iter().position(|r| *r == dj.bpm_range).unwrap_or(0))
        .on_change({
            let entity = cx.entity().downgrade();
            move |index, _, cx| {
                let range = BpmRange::ALL[index];
                let _ = entity.update(cx, |this, cx| this.set(cx, |s| s.dj.bpm_range = range));
            }
        });
    layout::panel(
        "For your sets",
        vec![
            layout::row("Key notation", "", notation),
            layout::row("BPM range", "", range),
            layout::row(
                "Hot cue keys",
                "1 to 8 set cues, O loops, [ and ] jump",
                switch("onboarding-dj-keys", dj.tools, |s, on| s.dj.tools = on, cx),
            ),
        ],
    )
    .into_any_element()
}

fn everyday(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let settings = this.settings(cx).clone();
    let mut rows = vec![layout::row(
        "Level the volume",
        "Quiet and loud tracks play at about the same volume",
        switch("onboarding-level", settings.playback.normalize_volume, |s, on| s.playback.normalize_volume = on, cx),
    )];
    if cfg!(target_os = "macos") {
        rows.push(layout::row(
            "Show in the menu bar",
            "What's playing, with play and skip, beside the clock",
            switch("onboarding-menubar", settings.general.menu_bar_icon, |s, on| s.general.menu_bar_icon = on, cx),
        ));
    }
    layout::panel("For everyday listening", rows).into_any_element()
}

fn collection(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let library = this.settings(cx).library.clone();
    layout::panel(
        "For your collection",
        vec![
            layout::row(
                "Folder artwork",
                "A cover.jpg beside the files fills in missing art",
                switch("onboarding-folder-art", library.folder_artwork, |s, on| s.library.folder_artwork = on, cx),
            ),
            layout::row(
                "Rescan on launch",
                "Picks up files that changed while Playhead was closed",
                switch("onboarding-rescan", library.rescan_on_launch, |s, on| s.library.rescan_on_launch = on, cx),
            ),
        ],
    )
    .into_any_element()
}

/// The theme bar's segment for the saved preference.
pub fn theme_index(theme: ThemePreference) -> usize {
    ThemePreference::ALL.iter().position(|t| *t == theme).unwrap_or(2)
}

pub fn set_theme(this: &Onboarding, index: usize, cx: &mut App) {
    let theme = ThemePreference::ALL[index];
    this.set(cx, |s| s.appearance.theme = theme);
}

pub fn screen(this: &Onboarding, _: &mut Window, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let panels: Vec<AnyElement> = Listener::ALL
        .into_iter()
        .filter(|listener| this.picked.contains(listener))
        .map(|listener| match listener {
            Listener::Audiophile => ears(this, cx),
            Listener::Dj => sets(this, cx),
            Listener::Casual => everyday(this, cx),
            Listener::Collector => collection(this, cx),
        })
        .collect();
    let line = if panels.is_empty() {
        "Nothing picked, so here's the one choice everyone gets. Settings has the rest."
    } else {
        "These come from what you picked. Skip anything you like, Settings has the rest."
    };
    let count = panels.len();
    let theme = theme_index(this.settings(cx).appearance.theme);
    let entity = cx.entity().downgrade();
    let themes = themes::section(
        clock,
        0.14 + count as f32 * 0.06,
        "Auto follows your system's light and dark",
        theme,
        move |index, _, cx| {
            let _ = entity.update(cx, |this, cx| set_theme(this, index, cx));
        },
    );
    let body = div()
        .child(
            div()
                .mt(px(22.0))
                .grid()
                .grid_cols(2)
                .gap(px(14.0))
                .children(
                    panels
                        .into_iter()
                        .enumerate()
                        .map(|(index, panel)| rise(clock, 0.14 + index as f32 * 0.06, panel).h_full()),
                ),
        )
        .child(themes.mt(px(22.0)));
    layout::page()
        .child(layout::screen(clock, "A few things for how you listen", line, body))
        .child(layout::nav(
            clock,
            Some(("Back", Box::new(cx.listener(|this, _, _, cx| this.back(cx))))),
            None,
            ("Start listening", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}
