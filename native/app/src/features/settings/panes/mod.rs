//! Each pane as its headed sections of rows, and the small builders that turn a control's
//! change into a saved setting.

mod accounts;
mod appearance;
mod data;
mod dj;
mod general;
mod health;
mod library;
mod playback;
mod scanning;
mod shortcuts;
mod sound;

use gpui_kit::{App, Context, Window};
use playhead_model::settings::{AppSettings, SettingsCategory};

pub use health::CareTool;

use super::dialog::SettingsDialog;
use super::rows::Section;

pub fn sections(
    this: &mut SettingsDialog,
    category: SettingsCategory,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> Vec<Section> {
    match category {
        SettingsCategory::General => general::sections(this, cx),
        SettingsCategory::Library => library::sections(this, cx),
        SettingsCategory::Health => health::sections(this, cx),
        SettingsCategory::Playback => playback::sections(this, cx),
        SettingsCategory::Sound => sound::sections(this, cx),
        SettingsCategory::Dj => dj::sections(this, cx),
        SettingsCategory::Appearance => appearance::sections(this, window, cx),
        SettingsCategory::Shortcuts => shortcuts::sections(this, cx),
        SettingsCategory::Accounts => accounts::sections(this, cx),
        SettingsCategory::Data => data::sections(this, cx),
    }
}

/// A switch's change, saved through `edit`.
pub fn toggle(
    cx: &Context<SettingsDialog>,
    edit: fn(&mut AppSettings, bool),
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let entity = cx.entity();
    move |on: &bool, _: &mut Window, cx: &mut App| {
        let on = *on;
        entity.update(cx, |this, cx| this.set(cx, |settings| edit(settings, on)));
    }
}

/// A segmented choice among `values`, saved through `edit`.
pub fn choose<T: Copy + 'static>(
    cx: &Context<SettingsDialog>,
    values: Vec<T>,
    edit: fn(&mut AppSettings, T),
) -> impl Fn(usize, &mut Window, &mut App) + 'static {
    let entity = cx.entity();
    move |index: usize, _: &mut Window, cx: &mut App| {
        let Some(&value) = values.get(index) else {
            return;
        };
        entity.update(cx, |this, cx| this.set(cx, |settings| edit(settings, value)));
    }
}

/// Where `value` sits among `values`, or the first.
pub fn position<T: PartialEq>(values: &[T], value: &T) -> usize {
    values.iter().position(|v| v == value).unwrap_or(0)
}
