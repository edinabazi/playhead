//! The new listener's last step: one panel per listener type picked, with the few choices that
//! matter for it, then the theme for everyone. The listener types already set these; this is
//! where they can be checked and changed before the first track.

use gpui_kit::{div, prelude::*, px, AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled, Window};
use playhead_model::onboarding::Listener;
use playhead_model::settings::{AppSettings, BpmRange, KeyNotation, ThemePreference};

use super::motion::rise;
use super::{layout, nav, themes, Onboarding};
use crate::theme;
use crate::widgets::icon::Icon;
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
    let mut rows = vec![layout::row("Output", "", output)];
    if cfg!(target_os = "macos") {
        rows.push(layout::row(
            "Exclusive access",
            "",
            switch("onboarding-exclusive", settings.exclusive_mode, |s, on| s.playback.exclusive_mode = on, cx),
        ));
        rows.push(layout::row(
            "Match the sample rate",
            "",
            switch("onboarding-rate", settings.auto_sample_rate, |s, on| s.playback.auto_sample_rate = on, cx),
        ));
    } else {
        rows.push(layout::row(
            "Level the volume",
            "",
            switch("onboarding-level-ears", settings.normalize_volume, |s, on| s.playback.normalize_volume = on, cx),
        ));
    }
    layout::group("For your ears", rows).into_any_element()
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
    layout::group(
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
        "",
        switch("onboarding-level", settings.playback.normalize_volume, |s, on| s.playback.normalize_volume = on, cx),
    )];
    if cfg!(target_os = "macos") {
        rows.push(layout::row(
            "Show in the menu bar",
            "",
            switch("onboarding-menubar", settings.general.menu_bar_icon, |s, on| s.general.menu_bar_icon = on, cx),
        ));
    }
    layout::group("For everyday listening", rows).into_any_element()
}

fn collection(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let library = this.settings(cx).library.clone();
    layout::group(
        "For your collection",
        vec![
            layout::row(
                "Folder artwork",
                "Uses a cover.jpg beside the files",
                switch("onboarding-folder-art", library.folder_artwork, |s, on| s.library.folder_artwork = on, cx),
            ),
            layout::row(
                "Rescan on launch",
                "",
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
    let groups: Vec<AnyElement> = Listener::ALL
        .into_iter()
        .filter(|listener| this.picked.contains(listener))
        .map(|listener| match listener {
            Listener::Audiophile => ears(this, cx),
            Listener::Dj => sets(this, cx),
            Listener::Casual => everyday(this, cx),
            Listener::Collector => collection(this, cx),
        })
        .collect();
    let count = groups.len();
    let line: SharedString = "Defaults for how you listen".into();
    let selected = theme_index(this.settings(cx).appearance.theme);
    let entity = cx.entity().downgrade();
    let themes = themes::section(clock, 0.12 + count as f32 * 0.06, selected, move |index, _, cx| {
        let _ = entity.update(cx, |this, cx| set_theme(this, index, cx));
    });
    // Two groups to a row, and a row of one sits in the middle rather than on the left.
    let gap = theme::SPACE_9 + theme::SPACE_6;
    let group_w = (layout::WIDE - gap) / 2.0;
    // Three or four groups are two rows of settings: everything tightens so the themes still
    // show without scrolling.
    let tight = count > 2;
    let body = div()
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap_x(px(gap))
                .gap_y(px(if tight { theme::SPACE_6 } else { theme::SPACE_8 }))
                .children(groups.into_iter().enumerate().map(|(index, group)| {
                    rise(clock, 0.12 + index as f32 * 0.06, div().w(px(group_w)).child(group))
                })),
        )
        .child(themes.when(count > 0, |themes| themes.mt(px(if tight { theme::SPACE_7 } else { theme::SPACE_9 }))));
    layout::page()
        .child(layout::screen_spaced(
            clock,
            if tight {
                layout::header_bare(clock, "Fine-tune", Some(line))
            } else {
                layout::header(clock, Icon::SlidersHorizontal, "Fine-tune", Some(line))
            },
            if count > 1 { layout::WIDE } else { layout::COLUMN },
            if tight { theme::SPACE_9 } else { theme::SPACE_9 + theme::SPACE_4 },
            body,
        ))
        .child(nav::bar(this, cx))
        .into_any_element()
}
