//! DJ: the hot cue, loop and jump keys, how keys and BPM read in the list and the player, and
//! where rekordbox and Traktor exports go.

use gpui_kit::{Context, PathPromptOptions};
use playhead_model::settings::{BpmRange, KeyNotation, JUMP_SIZES, LOOP_LENGTHS};

use super::{choose, position, toggle};
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{button, index_of, section, segmented, switch, Section};
use crate::widgets::ButtonVariant;

const NOTATION_WIDTH: f32 = 68.0;
const BPM_WIDTH: f32 = 62.0;
const BARS_WIDTH: f32 = 36.0;

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    let dj = this.saved(cx).dj.clone();
    let mut keys = vec![switch(
        "dj-tools",
        "DJ keys",
        "1–8 for hot cues, O for a loop, [ and ] to jump",
        dj.tools,
        toggle(cx, |s, on| s.dj.tools = on),
    )
    .also("hot cues loop jump keyboard")];
    if dj.tools {
        keys.push(
            segmented(
                "loop-length",
                "Loop length",
                "Bars that O loops from the playhead",
                LOOP_LENGTHS.map(|(label, _)| label),
                index_of(&LOOP_LENGTHS, dj.loop_bars),
                BARS_WIDTH,
                choose(cx, LOOP_LENGTHS.map(|(_, v)| v).to_vec(), |s, bars| {
                    s.dj.loop_bars = bars
                }),
            )
            .also("bars beats"),
        );
        keys.push(
            segmented(
                "jump-size",
                "Jump size",
                "Bars that [ and ] move; twice as far with Option",
                JUMP_SIZES.map(|(label, _)| label),
                index_of(&JUMP_SIZES, dj.jump_bars),
                BARS_WIDTH,
                choose(cx, JUMP_SIZES.map(|(_, v)| v).to_vec(), |s, bars| {
                    s.dj.jump_bars = bars
                }),
            )
            .also("bars beats seek skip"),
        );
    }
    let notations = KeyNotation::ALL.to_vec();
    let ranges = BpmRange::ALL.to_vec();
    let reading = vec![
        segmented(
            "key-notation",
            "Key notation",
            "How keys read in the list and the player",
            KeyNotation::ALL.map(KeyNotation::label),
            position(&notations, &dj.key_notation),
            NOTATION_WIDTH,
            choose(cx, notations.clone(), |s, notation| {
                s.dj.key_notation = notation
            }),
        )
        .also("camelot open key musical harmonic"),
        segmented(
            "bpm-range",
            "BPM range",
            "Halves or doubles a BPM read outside it",
            BpmRange::ALL.map(BpmRange::label),
            position(&ranges, &dj.bpm_range),
            BPM_WIDTH,
            choose(cx, ranges.clone(), |s, range| s.dj.bpm_range = range),
        )
        .also("tempo double half"),
        switch(
            "keep-bitrate-and-bpm",
            "Keep bitrate and BPM visible",
            "Show both when available, even on lossless tracks",
            dj.keep_bitrate_and_bpm,
            toggle(cx, |s, on| s.dj.keep_bitrate_and_bpm = on),
        )
        .also("kbps tempo bit rate player"),
    ];
    vec![
        section("Keys", keys),
        section("Reading", reading),
        section("Exports", vec![export_folder(dj.export_folder, cx)]),
        section("Imports", vec![djay_pro_cues(this)]),
    ]
}

fn djay_pro_cues(this: &SettingsDialog) -> crate::features::settings::rows::Item {
    let detected = this.djay_db_path.clone();
    let (description, label) = match &detected {
        Some(path) => {
            let shown = path
                .parent()
                .map(|p| shorten_home(&p.to_string_lossy()))
                .unwrap_or_else(|| shorten_home(&path.to_string_lossy()));
            (
                format!("Import saved hot cues from {shown}"),
                "Import",
            )
        }
        None => (
            "Import saved hot cues from a djay Pro MediaLibrary.db file".to_string(),
            "Choose…",
        ),
    };
    let import = this.hooks.import_djay.clone();
    button(
        "dj-import-djay-cues",
        "djay Pro cue points",
        &description,
        label,
        ButtonVariant::Secondary,
        Box::new(move |_, window, cx| import(detected.clone(), window, cx)),
    )
    .also("djay pro cue points hot cues markers import")
}

/// Where rekordbox and Traktor exports start: a folder, or Documents.
fn export_folder(
    folder: Option<String>,
    cx: &mut Context<SettingsDialog>,
) -> crate::features::settings::rows::Item {
    let description = folder
        .as_deref()
        .map(shorten_home)
        .unwrap_or_else(|| "rekordbox and Traktor exports start in Documents".to_string());
    let entity = cx.entity();
    button(
        "dj-export-folder",
        "Export folder",
        &description,
        "Choose…",
        ButtonVariant::Secondary,
        Box::new(move |_, _, cx| {
            let picked = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: None,
            });
            let entity = entity.clone();
            cx.spawn(async move |cx| {
                let Ok(Ok(Some(paths))) = picked.await else {
                    return;
                };
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                let path = path.to_string_lossy().into_owned();
                entity.update(cx, |this, cx| {
                    this.set(cx, |settings| settings.dj.export_folder = Some(path))
                });
            })
            .detach();
        }),
    )
    .also("rekordbox traktor xml nml export")
}

/// `/Users/name/Music/DJ` as `~/Music/DJ`.
fn shorten_home(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && path.starts_with(&home) => {
            format!("~{}", &path[home.len()..])
        }
        _ => path.to_string(),
    }
}
