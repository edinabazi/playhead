//! The Playback, Appearance and Integrations panes, as headed sections of floating rows.

use gpui_kit::{
    div, prelude::*, AnyElement, App, Context, IntoElement, ParentElement, Styled, Window,
};
use playhead_model::actions::Change;
use playhead_model::settings::{
    footer_status, AppSettings, PlaybackSettings, PlayerTools, ThemePreference, SEEK_STEPS,
    VOLUME_STEPS,
};
use playhead_model::shell::ShellKey;

use super::dialog::SettingsDialog;
use super::rows::{body, footer, row, section, section_with, segmented_row, switch_row, text};

/// Seek and volume steps share a segment width; the theme's words are longer.
const STEP_WIDTH: f32 = 52.0;
const THEME_WIDTH: f32 = 60.0;

/// The index of `value` among `options`, or the first.
fn index_of(options: &[(&str, f64)], value: f64) -> usize {
    options
        .iter()
        .position(|&(_, option)| option == value)
        .unwrap_or(0)
}

pub fn playback(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let playback = &this.draft.playback;
    let changed = this.draft.playback_changed(this.saved(cx));
    let step = |options: &'static [(&'static str, f64)],
                edit: fn(&mut PlaybackSettings, f64),
                cx: &mut Context<SettingsDialog>| {
        let entity = cx.entity();
        move |index: usize, _: &mut Window, cx: &mut App| {
            let value = options[index].1;
            entity.update(cx, |this, cx| {
                this.edit(cx, |draft| edit(&mut draft.playback, value))
            });
        }
    };
    let toggle = |field: fn(&mut PlaybackSettings) -> &mut bool,
                  cx: &mut Context<SettingsDialog>| {
        let entity = cx.entity();
        move |checked: &bool, _: &mut Window, cx: &mut App| {
            let checked = *checked;
            entity.update(cx, |this, cx| {
                this.edit(cx, |draft| *field(&mut draft.playback) = checked)
            });
        }
    };
    let keyboard = vec![
        segmented_row(
            "seek-step",
            "Seek step",
            "How far the left and right arrows jump.",
            SEEK_STEPS.map(|(label, _)| label),
            index_of(&SEEK_STEPS, playback.seek_step_seconds),
            STEP_WIDTH,
            step(&SEEK_STEPS, |p, v| p.seek_step_seconds = v, cx),
        ),
        segmented_row(
            "volume-step",
            "Volume step",
            "How much the up and down arrows change volume.",
            VOLUME_STEPS.map(|(label, _)| label),
            index_of(&VOLUME_STEPS, playback.volume_step_percent),
            STEP_WIDTH,
            step(&VOLUME_STEPS, |p, v| p.volume_step_percent = v, cx),
        ),
    ];
    let playing = vec![
        switch_row(
            "normalize-volume",
            "Normalise volume",
            "Keep loudness even from one track to the next.",
            playback.normalize_volume,
            toggle(|p| &mut p.normalize_volume, cx),
        ),
        switch_row(
            "remember-positions",
            "Remember playback position",
            "Resume tracks where you left off.",
            playback.remember_track_positions,
            toggle(|p| &mut p.remember_track_positions, cx),
        ),
        switch_row(
            "restore-session",
            "Restore last session",
            "Reopen the last track, paused where you stopped.",
            playback.restore_last_session,
            toggle(|p| &mut p.restore_last_session, cx),
        ),
        switch_row(
            "skip-unavailable",
            "Skip unavailable tracks",
            "Play the next track when a file can't be loaded.",
            playback.skip_unavailable_tracks,
            toggle(|p| &mut p.skip_unavailable_tracks, cx),
        ),
    ];
    let sections = vec![
        section("Keyboard", keyboard).into_any_element(),
        section("Playing", playing).into_any_element(),
    ];
    pane(
        body("playback-pane", sections),
        footer(
            footer_status("Playback", changed),
            changed,
            Box::new(cx.listener(|this, _, _, cx| {
                let saved = this.saved(cx).clone();
                this.edit(cx, |draft| draft.reset_playback(&saved));
            })),
            Box::new(cx.listener(|this, _, window, cx| {
                this.save(|draft, settings| draft.apply_playback(settings), window, cx)
            })),
        ),
    )
}

/// A pane's sections over its footer.
pub fn pane(body: AnyElement, footer: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(body)
        .child(footer)
        .into_any_element()
}

pub fn appearance(
    this: &mut SettingsDialog,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    if this.previewing && !cx.has_active_drag() {
        this.previewing = false;
        (this.hooks.preview_transparency)(Some(this.draft.appearance.app_transparency), window, cx);
    }
    let previewing = this.previewing;
    let changed = this.draft.appearance_changed(this.saved(cx));
    let theme_choice = ThemePreference::ALL
        .iter()
        .position(|&choice| choice == this.draft.appearance.theme)
        .unwrap_or(0);
    let entity = cx.entity();
    let pick_theme = move |index: usize, _: &mut Window, cx: &mut App| {
        let choice = ThemePreference::ALL[index];
        entity.update(cx, |this, cx| {
            this.edit(cx, |draft| draft.appearance.theme = choice)
        });
    };
    let entity = cx.entity();
    let reduce_motion = move |checked: &bool, _: &mut Window, cx: &mut App| {
        let checked = *checked;
        entity.update(cx, |this, cx| {
            this.edit(cx, |draft| draft.appearance.reduce_motion = checked)
        });
    };
    // While the transparency slider is dragged, only it shows, so the window behind is seen.
    let hide = |element: AnyElement| {
        div()
            .when(previewing, |e| e.opacity(0.0))
            .child(element)
            .into_any_element()
    };
    let transparency = row(
        text(
            "Transparency",
            "How much of the desktop shows through Playhead.",
        )
        .when(previewing, |text| text.opacity(0.0)),
        Some(super::transparency::slider(this, window, cx)),
    )
    .into_any_element();
    let window_rows = vec![
        hide(segmented_row(
            "theme",
            "Theme",
            "Follow your computer, or keep one.",
            ThemePreference::ALL.map(ThemePreference::label),
            theme_choice,
            THEME_WIDTH,
            pick_theme,
        )),
        transparency,
        hide(switch_row(
            "reduce-motion",
            "Reduce motion",
            "Swap movement for short fades.",
            this.draft.appearance.reduce_motion,
            reduce_motion,
        )),
    ];
    let player = vec![
        tool_row(
            this,
            "tool-lyrics",
            "Lyrics",
            "Show the Lyrics button in the player.",
            |tools| &mut tools.lyrics,
            cx,
        ),
        tool_row(
            this,
            "tool-equalizer",
            "Equalizer",
            "Offer the equalizer in the Sound panel. Off, it stops shaping the sound.",
            |tools| &mut tools.equalizer,
            cx,
        ),
        tool_row(
            this,
            "tool-levels",
            "Level meters",
            "Show the Levels button in the player.",
            |tools| &mut tools.level_meters,
            cx,
        ),
    ];
    // No window corners setting: corners are the OS's own on every platform (see "Native over
    // hacks" in docs/gpui-rewrite.md), so the stored radius is kept only for Electron.
    let sections = vec![
        section_with("Window", window_rows, previewing).into_any_element(),
        hide(section("Player", player).into_any_element()),
    ];
    let body = body("appearance-pane", sections);
    if previewing {
        return pane(body, div().into_any_element());
    }
    pane(
        body,
        footer(
            footer_status("Appearance", changed),
            changed,
            Box::new(cx.listener(|this, _, window, cx| {
                let saved = this.saved(cx).clone();
                this.edit(cx, |draft| draft.reset_appearance(&saved));
                (this.hooks.preview_transparency)(None, window, cx);
            })),
            Box::new(cx.listener(|this, _, window, cx| {
                (this.hooks.preview_transparency)(None, window, cx);
                this.save(
                    |draft, settings| draft.apply_appearance(settings),
                    window,
                    cx,
                )
            })),
        ),
    )
}

/// A switch for one of the player's tools (`PlayerTools`), saved with the pane.
fn tool_row(
    this: &SettingsDialog,
    id: &'static str,
    title: &'static str,
    description: &'static str,
    field: fn(&mut PlayerTools) -> &mut bool,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let mut tools = this.draft.appearance.tools;
    let on = *field(&mut tools);
    let entity = cx.entity();
    switch_row(id, title, description, on, move |checked: &bool, _, cx| {
        let checked = *checked;
        entity.update(cx, |this, cx| {
            this.edit(cx, |draft| *field(&mut draft.appearance.tools) = checked)
        });
    })
}

/// Connection status and the switches that already exist in settings. Signing in to Last.fm
/// and SoundCloud arrives with the integrations milestone; these switches save at once, as in
/// Electron, so this pane has no footer.
pub fn integrations(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let settings = this.saved(cx).clone();
    let library = this.library.clone();
    let save = move |edit: fn(&mut AppSettings, bool)| {
        let library = library.clone();
        move |checked: &bool, _: &mut Window, cx: &mut App| {
            let checked = *checked;
            library.update(cx, |library, cx| {
                library.update(cx, |shell| {
                    edit(&mut shell.settings, checked);
                    Change::keys(&[ShellKey::Settings])
                })
            });
        }
    };
    let status = |title: &'static str, description: &'static str| {
        row(text(title, description), None).into_any_element()
    };
    let sections = vec![
        section(
            "Last.fm",
            vec![
                status("Account", "Not connected. Connect to start scrobbling."),
                switch_row(
                    "lastfm-scrobble",
                    "Scrobble plays",
                    "Add finished plays to your listening history.",
                    settings.lastfm.scrobbling_enabled,
                    save(|settings, on| settings.lastfm.scrobbling_enabled = on),
                ),
            ],
        )
        .into_any_element(),
        section(
            "Discord",
            vec![switch_row(
                "discord",
                "Show in Discord",
                "Show what you're playing as your Discord status.",
                settings.discord.enabled,
                save(|settings, on| settings.discord.enabled = on),
            )],
        )
        .into_any_element(),
        section(
            "SoundCloud",
            vec![
                status(
                    "Account",
                    "Not connected. Connect to stream your collections.",
                ),
                switch_row(
                    "soundcloud-enabled",
                    "Show SoundCloud in the sidebar",
                    "Browse and play SoundCloud from Playhead.",
                    settings.soundcloud.enabled,
                    save(|settings, on| settings.soundcloud.enabled = on),
                ),
            ],
        )
        .into_any_element(),
    ];
    body("integrations-pane", sections)
}
