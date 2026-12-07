//! Playback: between tracks, loudness, and picking up where you left off.

use gpui_kit::{div, prelude::*, px, Context, IntoElement, MouseButton, Styled};
use playhead_model::settings::{
    set_remember_positions, DoubleClick, ReplayGainMode, CROSSFADE_STEPS,
};

use super::{choose, position, toggle};
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{
    index_of, row, section, segmented, switch, text, Item, Section,
};
use crate::widgets::field::Field;

const CROSSFADE_WIDTH: f32 = 44.0;
const MODE_WIDTH: f32 = 62.0;
const DOUBLE_CLICK_WIDTH: f32 = 74.0;
const MARKER_FIELD_WIDTH: f32 = 180.0;

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    let playback = this.saved(cx).playback.clone();
    let modes = vec![ReplayGainMode::Track, ReplayGainMode::Album];
    let clicks = DoubleClick::ALL.to_vec();
    let playing = vec![
        segmented(
            "double-click",
            "Double-click a track",
            "Play the list from there, play it next, or add it to the queue",
            DoubleClick::ALL.map(DoubleClick::label),
            position(&clicks, &playback.double_click),
            DOUBLE_CLICK_WIDTH,
            choose(cx, clicks.clone(), |s, click| {
                s.playback.double_click = click
            }),
        )
        .also("double click row enter queue"),
        segmented(
            "crossfade",
            "Crossfade",
            "Gapless when off, or blend tracks",
            CROSSFADE_STEPS.map(|(label, _)| label),
            index_of(&CROSSFADE_STEPS, playback.crossfade_seconds),
            CROSSFADE_WIDTH,
            choose(cx, CROSSFADE_STEPS.map(|(_, v)| v).to_vec(), |s, v| {
                s.playback.crossfade_seconds = v
            }),
        )
        .also("gapless fade blend"),
        switch(
            "skip-unavailable",
            "Skip unavailable tracks",
            "When a file can't be loaded",
            playback.skip_unavailable_tracks,
            toggle(cx, |s, on| s.playback.skip_unavailable_tracks = on),
        ),
        switch(
            "auto-pause-disconnect",
            "Pause on headphone disconnect",
            "When headphones or an external DAC go away",
            playback.auto_pause_on_disconnect,
            toggle(cx, |s, on| s.playback.auto_pause_on_disconnect = on),
        ),
    ];
    let loudness = vec![
        switch(
            "normalize-volume",
            "Normalise volume",
            "Even loudness across tracks",
            playback.normalize_volume,
            toggle(cx, |s, on| s.playback.normalize_volume = on),
        )
        .also("replaygain normalize loudness"),
        segmented(
            "replaygain-mode",
            "Normalisation mode",
            "Track evens each song; Album keeps album dynamics",
            ["Track", "Album"],
            position(&modes, &playback.replay_gain_mode),
            MODE_WIDTH,
            choose(cx, modes.clone(), |s, mode| {
                s.playback.replay_gain_mode = mode
            }),
        )
        .also("replaygain"),
    ];
    let resuming = vec![
        switch(
            "remember-positions",
            "Remember playback position",
            "Resume tracks where you left off",
            playback.remember_track_positions,
            toggle(cx, set_remember_positions),
        ),
        switch(
            "restore-session",
            "Restore last session",
            "Reopens paused where you stopped",
            playback.restore_last_session,
            toggle(cx, |s, on| s.playback.restore_last_session = on),
        ),
    ];
    let mut markers = vec![switch(
        "marker-playback",
        "Play between markers",
        "Start tracks at a named marker and skip to the next at another",
        playback.marker_playback.enabled,
        toggle(cx, |s, on| s.playback.marker_playback.enabled = on),
    )
    .also("marker intro outro breakdown skip cue start end")];
    if playback.marker_playback.enabled {
        markers.push(
            marker_field(
                "Start marker",
                "Jump here when a track starts (optional, case-insensitive)",
                &this.marker_start_input,
            )
            .also("intro breakdown cue skip"),
        );
        markers.push(
            marker_field(
                "End marker",
                "Advance to the next track here (optional, case-insensitive)",
                &this.marker_end_input,
            )
            .also("outro cue skip next"),
        );
    }
    vec![
        section("Playing", playing),
        section("Markers", markers),
        section("Loudness", loudness),
        section("Resuming", resuming),
    ]
}

fn marker_field(
    title: &str,
    description: &str,
    input: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
) -> Item {
    let control = div()
        .w(px(MARKER_FIELD_WIDTH))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(Field::new(input).compact())
        .into_any_element();
    Item::new(title, description, row(text(title, description), Some(control)))
}
