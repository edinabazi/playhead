//! The Playback, Appearance and Integrations panes, as headed sections of floating rows.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, Context, IntoElement, MouseButton, ParentElement, Styled,
    Window,
};
use playhead_core::resample::ResamplerQuality;
use playhead_model::actions::Change;
use playhead_model::settings::{
    footer_status, AppSettings, PlaybackSettings, PlayerTools, ReplayGainMode, ThemePreference,
    CROSSFADE_STEPS, SEEK_STEPS, VOLUME_STEPS,
};
use playhead_model::shell::ShellKey;

use super::dialog::SettingsDialog;
use super::rows::{body, footer, row, section, section_with, segmented_row, switch_row, text};
use crate::theme;
use crate::widgets::field::Field;
use crate::widgets::{Button, ButtonVariant};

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
            "Left and right arrows",
            SEEK_STEPS.map(|(label, _)| label),
            index_of(&SEEK_STEPS, playback.seek_step_seconds),
            STEP_WIDTH,
            step(&SEEK_STEPS, |p, v| p.seek_step_seconds = v, cx),
        ),
        segmented_row(
            "volume-step",
            "Volume step",
            "Up and down arrows",
            VOLUME_STEPS.map(|(label, _)| label),
            index_of(&VOLUME_STEPS, playback.volume_step_percent),
            STEP_WIDTH,
            step(&VOLUME_STEPS, |p, v| p.volume_step_percent = v, cx),
        ),
    ];
    let playing = vec![
        segmented_row(
            "crossfade",
            "Crossfade",
            "Gapless when off, or blend tracks",
            CROSSFADE_STEPS.map(|(label, _)| label),
            index_of(&CROSSFADE_STEPS, playback.crossfade_seconds),
            44.0,
            step(&CROSSFADE_STEPS, |p, v| p.crossfade_seconds = v, cx),
        ),
        switch_row(
            "normalize-volume",
            "Normalise volume",
            "Even loudness across tracks",
            playback.normalize_volume,
            toggle(|p| &mut p.normalize_volume, cx),
        ),
        switch_row(
            "remember-positions",
            "Remember playback position",
            "Resume tracks where you left off",
            playback.remember_track_positions,
            toggle(|p| &mut p.remember_track_positions, cx),
        ),
        switch_row(
            "restore-session",
            "Restore last session",
            "Reopens paused where you stopped",
            playback.restore_last_session,
            toggle(|p| &mut p.restore_last_session, cx),
        ),
        switch_row(
            "skip-unavailable",
            "Skip unavailable tracks",
            "When a file can't be loaded",
            playback.skip_unavailable_tracks,
            toggle(|p| &mut p.skip_unavailable_tracks, cx),
        ),
        switch_row(
            "auto-pause-disconnect",
            "Pause on headphone disconnect",
            "Pause playback if headphones or an external DAC disconnect",
            playback.auto_pause_on_disconnect,
            toggle(|p| &mut p.auto_pause_on_disconnect, cx),
        ),
    ];
    let mut engine = Vec::new();
    if playhead_core::coreaudio_hal::is_supported() {
        engine.push(switch_row(
            "exclusive-mode",
            "Exclusive mode (Hog)",
            "Direct hardware DAC access on wired outputs; mutes other apps while playing",
            playback.exclusive_mode,
            toggle(|p| &mut p.exclusive_mode, cx),
        ));
        engine.push(switch_row(
            "auto-sample-rate",
            "Auto sample-rate switching",
            "Match wired DAC clock to each track's native rate (skipped on Bluetooth)",
            playback.auto_sample_rate,
            toggle(|p| &mut p.auto_sample_rate, cx),
        ));
        if playback.exclusive_mode {
            engine.push(switch_row(
                "dop-output",
                "DSD as DoP",
                "Send DSD untouched to DACs that decode DoP; volume and EQ don't apply",
                playback.dop_output,
                toggle(|p| &mut p.dop_output, cx),
            ));
        }
    }
    let rg_mode_index = usize::from(playback.replay_gain_mode == ReplayGainMode::Album);
    let entity_rg = cx.entity();
    engine.push(segmented_row(
        "replaygain-mode",
        "Normalisation mode",
        "Track evens each song; Album keeps album dynamics",
        ["Track", "Album"],
        rg_mode_index,
        62.0,
        move |index: usize, _, cx| {
            let mode = if index == 1 {
                ReplayGainMode::Album
            } else {
                ReplayGainMode::Track
            };
            entity_rg.update(cx, |this, cx| {
                this.edit(cx, |draft| draft.playback.replay_gain_mode = mode)
            });
        },
    ));
    engine.push(switch_row(
        "memory-play",
        "Memory play",
        "Pre-load local tracks into RAM before playback",
        playback.memory_play,
        toggle(|p| &mut p.memory_play, cx),
    ));
    let resampler_index = usize::from(playback.resampler_quality == ResamplerQuality::High);
    let entity_resampler = cx.entity();
    engine.push(segmented_row(
        "resampler-quality",
        "Resampler quality",
        "Sinc filter precision when rate conversion is required",
        ["Standard", "High"],
        resampler_index,
        74.0,
        move |index: usize, _, cx| {
            let quality = if index == 1 {
                ResamplerQuality::High
            } else {
                ResamplerQuality::Standard
            };
            entity_resampler.update(cx, |this, cx| {
                this.edit(cx, |draft| draft.playback.resampler_quality = quality)
            });
        },
    ));

    let sections = vec![
        section("Keyboard", keyboard).into_any_element(),
        section("Playing", playing).into_any_element(),
        section("Audio engine", engine).into_any_element(),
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
        text("Transparency", "How much of the desktop shows through")
            .when(previewing, |text| text.opacity(0.0)),
        Some(super::transparency::slider(this, window, cx)),
    )
    .into_any_element();
    let window_rows = vec![
        hide(segmented_row(
            "theme",
            "Theme",
            "Auto follows your computer",
            ThemePreference::ALL.map(ThemePreference::label),
            theme_choice,
            THEME_WIDTH,
            pick_theme,
        )),
        transparency,
        hide(switch_row(
            "reduce-motion",
            "Reduce motion",
            "Short fades instead of movement",
            this.draft.appearance.reduce_motion,
            reduce_motion,
        )),
    ];
    let player = vec![
        tool_row(
            this,
            "tool-lyrics",
            "Lyrics",
            "A Lyrics button in the player",
            |tools| &mut tools.lyrics,
            cx,
        ),
        tool_row(
            this,
            "tool-equalizer",
            "Sound panel",
            "Equalizer, boost and speed. Off leaves the sound untouched",
            |tools| &mut tools.equalizer,
            cx,
        ),
        tool_row(
            this,
            "tool-levels",
            "Level meters",
            "A Levels button in the player",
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

/// Last.fm, Discord and SoundCloud connection controls and switches. Changes here take effect
/// immediately, so this pane has no Save footer.
pub fn integrations(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let settings = this.saved(cx).clone();
    let library = this.library.clone();
    let integrations = this.integrations.clone();
    let (lastfm_status, lastfm_busy, sc_status, sc_busy) = {
        let store = integrations.read(cx);
        (
            store.lastfm().clone(),
            store.lastfm_busy(),
            store.soundcloud().clone(),
            store.soundcloud_busy(),
        )
    };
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

    // --- Last.fm account row ---
    let lastfm_row = if lastfm_status.connected {
        let user = lastfm_status
            .username
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("Last.fm");
        let desc = if lastfm_status.queued_actions > 0 {
            format!(
                "Connected as {user} · {} queued",
                lastfm_status.queued_actions
            )
        } else {
            format!("Connected as {user}")
        };
        let store = integrations.clone();
        let control = Button::new("lastfm-disconnect", "Disconnect")
            .variant(ButtonVariant::Secondary)
            .disabled(lastfm_busy)
            .on_click(move |_, _, cx| {
                store.update(cx, |s, cx| s.disconnect_lastfm(cx));
            })
            .into_any_element();
        row(text("Account", desc), Some(control)).into_any_element()
    } else if lastfm_status.pending_auth {
        let desc = lastfm_status.last_error.clone().unwrap_or_else(|| {
            "Approve Playhead in your browser, then click Finish connecting.".into()
        });
        let store_cancel = integrations.clone();
        let store_finish = integrations.clone();
        let controls = div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_2))
            .child(
                Button::new("lastfm-cancel", "Cancel")
                    .variant(ButtonVariant::Ghost)
                    .disabled(lastfm_busy)
                    .on_click(move |_, _, cx| {
                        store_cancel.update(cx, |s, cx| s.cancel_lastfm_auth(cx));
                    }),
            )
            .child(
                Button::new(
                    "lastfm-finish",
                    if lastfm_busy {
                        "Connecting…"
                    } else {
                        "Finish connecting"
                    },
                )
                .variant(ButtonVariant::Primary)
                .disabled(lastfm_busy)
                .on_click(move |_, _, cx| {
                    store_finish.update(cx, |s, cx| s.complete_lastfm_auth(cx));
                }),
            )
            .into_any_element();
        row(text("Account", desc), Some(controls)).into_any_element()
    } else {
        let desc = lastfm_status
            .last_error
            .clone()
            .unwrap_or_else(|| "Not connected".into());
        let store = integrations.clone();
        let control = Button::new(
            "lastfm-connect",
            if lastfm_busy {
                "Opening…"
            } else {
                "Connect"
            },
        )
        .variant(ButtonVariant::Secondary)
        .disabled(lastfm_busy)
        .on_click(move |_, _, cx| {
            store.update(cx, |s, cx| s.start_lastfm_auth(cx));
        })
        .into_any_element();
        row(text("Account", desc), Some(control)).into_any_element()
    };

    // --- SoundCloud rows ---
    let mut soundcloud_rows = Vec::new();
    if sc_status.connected {
        let desc = match sc_status.username.as_deref().filter(|s| !s.is_empty()) {
            Some(user) => format!("Connected as {user}"),
            None => "Connected".into(),
        };
        let store = integrations.clone();
        let control = Button::new("soundcloud-disconnect", "Disconnect")
            .variant(ButtonVariant::Secondary)
            .disabled(sc_busy)
            .on_click(move |_, _, cx| {
                store.update(cx, |s, cx| s.disconnect_soundcloud(cx));
            })
            .into_any_element();
        soundcloud_rows.push(row(text("Account", desc), Some(control)).into_any_element());
    } else if sc_status.pending_auth {
        let desc = sc_status
            .last_error
            .clone()
            .unwrap_or_else(|| "Waiting for browser sign-in…".into());
        let store_cancel = integrations.clone();
        let store_retry = integrations.clone();
        let controls = div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_2))
            .child(
                Button::new("soundcloud-cancel", "Cancel")
                    .variant(ButtonVariant::Ghost)
                    .disabled(sc_busy)
                    .on_click(move |_, _, cx| {
                        store_cancel.update(cx, |s, cx| s.cancel_soundcloud_auth(cx));
                    }),
            )
            .child(
                Button::new("soundcloud-reopen", "Open again")
                    .variant(ButtonVariant::Secondary)
                    .disabled(sc_busy)
                    .on_click(move |_, _, cx| {
                        store_retry.update(cx, |s, cx| s.start_soundcloud_auth(cx));
                    }),
            )
            .into_any_element();
        soundcloud_rows.push(row(text("Account", desc), Some(controls)).into_any_element());

        let input = this.soundcloud_callback_input.clone();
        let store_complete = integrations.clone();
        let input_for_click = input.clone();
        let paste_row = div()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_3))
            .px(px(theme::SPACE_5))
            .py(px(theme::SPACE_4))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(text(
                "Manual callback",
                "If your browser didn't hand off playhead:// automatically, paste the redirect URL or code here.",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_2))
                    .child(div().flex_1().min_w_0().child(Field::new(&input).compact()))
                    .child(
                        Button::new(
                            "soundcloud-complete",
                            if sc_busy { "Connecting…" } else { "Complete" },
                        )
                        .variant(ButtonVariant::Primary)
                        .disabled(sc_busy)
                        .on_click(move |_, window, cx| {
                            let value = input_for_click.read(cx).value().to_string();
                            if !value.trim().is_empty() {
                                input_for_click.update(cx, |state, cx| {
                                    state.set_value("", window, cx);
                                });
                                store_complete.update(cx, |s, cx| {
                                    s.complete_soundcloud_auth(value, cx);
                                });
                            }
                        }),
                    ),
            )
            .into_any_element();
        soundcloud_rows.push(paste_row);
    } else {
        let desc = sc_status
            .last_error
            .clone()
            .unwrap_or_else(|| "Not connected".into());
        let store = integrations.clone();
        let control = Button::new(
            "soundcloud-connect",
            if sc_busy { "Opening…" } else { "Connect" },
        )
        .variant(ButtonVariant::Secondary)
        .disabled(sc_busy)
        .on_click(move |_, _, cx| {
            store.update(cx, |s, cx| s.start_soundcloud_auth(cx));
        })
        .into_any_element();
        soundcloud_rows.push(row(text("Account", desc), Some(control)).into_any_element());
    }
    soundcloud_rows.push(switch_row(
        "soundcloud-enabled",
        "Show SoundCloud in the sidebar",
        "Your SoundCloud collections",
        settings.soundcloud.enabled,
        save(|settings, on| settings.soundcloud.enabled = on),
    ));

    let mut sections = vec![section(
        "Last.fm",
        vec![
            lastfm_row,
            switch_row(
                "lastfm-scrobble",
                "Scrobble plays",
                "Send finished plays to Last.fm",
                settings.lastfm.scrobbling_enabled,
                save(|settings, on| settings.lastfm.scrobbling_enabled = on),
            ),
        ],
    )
    .into_any_element()];
    if playhead_core::discord::is_configured() {
        sections.push(
            section(
                "Discord",
                vec![switch_row(
                    "discord",
                    "Show in Discord",
                    "What you're playing, as your status",
                    settings.discord.enabled,
                    save(|settings, on| settings.discord.enabled = on),
                )],
            )
            .into_any_element(),
        );
    }
    sections.push(section("SoundCloud", soundcloud_rows).into_any_element());
    body("integrations-pane", sections)
}
