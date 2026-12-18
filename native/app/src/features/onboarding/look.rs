//! The last step of both flows: the theme, and for a new listener where their music is up to, so
//! they know they can start before the folders have finished reading.

use gpui_kit::{div, prelude::*, px, AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled};
use playhead_model::onboarding::Flow;
use playhead_model::settings::ThemePreference;

use super::motion::rise;
use super::upgrade_welcome::number;
use super::{layout, mark, themes, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};

/// The theme picker's card for the saved preference.
fn theme_index(theme: ThemePreference) -> usize {
    ThemePreference::ALL.iter().position(|t| *t == theme).unwrap_or(0)
}

fn set_theme(this: &Onboarding, index: usize, cx: &mut App) {
    let theme = ThemePreference::ALL[index];
    this.set(cx, |s| s.appearance.theme = theme);
}

fn tracks(n: usize) -> String {
    if n == 1 {
        "1 track".into()
    } else {
        format!("{} tracks", number(n))
    }
}

/// Where a new listener's music is up to, in one quiet line.
fn status(this: &Onboarding, cx: &mut Context<Onboarding>) -> Option<AnyElement> {
    if this.flow != Flow::NewListener {
        return None;
    }
    let clock = this.clock(cx);
    let library = this.stores.library.read(cx);
    let count: usize = library.shell().folders.iter().map(|folder| folder.track_ids.len()).sum();
    let has_folders = !library.shell().folders.is_empty();
    let reading = this.stores.scan.read(cx).running();
    let line: SharedString = if reading {
        format!("{} read so far. Start now and the rest arrives as you listen.", tracks(count)).into()
    } else if has_folders {
        format!("{} ready to play.", tracks(count)).into()
    } else {
        "No music yet. Add a folder whenever you like from the sidebar.".into()
    };
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_4))
            .text_style(TextStyle::Footnote)
            .text_color(theme::muted())
            .when(reading, |row| row.child(mark::busy(clock, 14.0)))
            .child(line)
            .into_any_element(),
    )
}

pub fn screen(this: &Onboarding, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let selected = theme_index(this.settings(cx).appearance.theme);
    let entity = cx.entity().downgrade();
    let picker = themes::picker(clock, 0.12, selected, move |index, _, cx| {
        let _ = entity.update(cx, |this, cx| set_theme(this, index, cx));
    });
    let line = if cfg!(target_os = "macos") {
        "Auto follows your Mac between light and dark. You can change this any time."
    } else {
        "Auto follows your system between light and dark. You can change this any time."
    };
    let status = status(this, cx);
    layout::page()
        .child(layout::screen(
            clock,
            "Pick a look",
            line,
            layout::WIDE,
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(picker)
                .children(status.map(|status| rise(clock, 0.3, div().mt(px(theme::SPACE_9 + theme::SPACE_9)).child(status)))),
        ))
        .into_any_element()
}
