//! Library health: each check as its count, what it means, and the button that opens it.
//! Duplicates, missing files and the lossless check open their own windows over Settings.

use gpui_kit::{div, Context, IntoElement, ParentElement, SharedString, Styled};
use playhead_model::health::{plural, HealthCounts};

use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{button, control, section, Item, Section};
use crate::stores::analysis::BatchStatus;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::{Button, ButtonVariant};

/// A care window the pane asks the app to open.
#[derive(Clone, Copy, Debug)]
pub enum CareTool {
    Duplicates,
    MissingFiles,
    LosslessCheck,
}

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    let health = this.health.read(cx);
    let counts = health.counts();
    let summary = if health.counting() && counts.problems().is_none() {
        "Checking…".to_string()
    } else {
        counts.summary()
    };
    vec![section(
        SharedString::from(summary),
        vec![
            duplicates(this, counts),
            missing(this, counts),
            lossless(this, counts),
            analysis(this, counts, cx),
        ],
    )]
}

fn open(this: &SettingsDialog, tool: CareTool) -> crate::features::settings::rows::Click {
    let care = this.hooks.care.clone();
    Box::new(move |_, window, cx| care(tool, window, cx))
}

fn duplicates(this: &SettingsDialog, counts: HealthCounts) -> Item {
    let title = match counts.duplicates {
        None => "Duplicates".to_string(),
        Some(0) => "No duplicates".to_string(),
        Some(n) => plural(n, "set of duplicates", "sets of duplicates"),
    };
    button(
        "health-duplicates",
        &title,
        "Copies of the same track. Compare their quality and keep the best",
        "Review",
        ButtonVariant::Secondary,
        open(this, CareTool::Duplicates),
    )
    .also("duplicates copies same track keep best")
}

fn missing(this: &SettingsDialog, counts: HealthCounts) -> Item {
    let title = match counts.missing {
        None => "Missing files".to_string(),
        Some(0) => "No missing files".to_string(),
        Some(n) => plural(n, "missing file", "missing files"),
    };
    button(
        "health-missing",
        &title,
        "Files that moved or were deleted. Relink them without losing playlists or hot cues",
        "Relink",
        ButtonVariant::Secondary,
        open(this, CareTool::MissingFiles),
    )
    .also("missing files relink moved deleted")
}

fn lossless(this: &SettingsDialog, counts: HealthCounts) -> Item {
    let title = match counts.suspect {
        None => "Lossless files".to_string(),
        Some(0) => "No suspect lossless files".to_string(),
        Some(n) => plural(n, "suspect lossless file", "suspect lossless files"),
    };
    let description = match counts.unchecked {
        Some(0) => "Every FLAC and WAV has been checked for an MP3 inside".to_string(),
        Some(n) => format!(
            "FLAC and WAV made from MP3s. {} not checked yet",
            plural(n, "file", "files")
        ),
        None => "FLAC and WAV made from MP3s".to_string(),
    };
    button(
        "health-lossless",
        &title,
        &description,
        "Check",
        ButtonVariant::Secondary,
        open(this, CareTool::LosslessCheck),
    )
    .also("lossless fake flac wav upsampled transcode check")
}

fn analysis(this: &SettingsDialog, counts: HealthCounts, cx: &mut Context<SettingsDialog>) -> Item {
    let batch = this.analysis.read(cx).batch().clone();
    let scanning = this.library.read(cx).scanning();
    let title = match counts.unanalysed {
        None => "Analysis".to_string(),
        Some(0) => "Every track is analysed".to_string(),
        Some(n) => plural(n, "track without analysis", "tracks without analysis"),
    };
    let description = match batch.status {
        BatchStatus::Preparing => "Finding tracks to analyse…".to_string(),
        BatchStatus::Running if !batch.current_title.is_empty() => {
            format!("Analysing {}", batch.current_title)
        }
        BatchStatus::Running => "Analysing your library".to_string(),
        _ => "Waveforms and BPM, worked out from the audio".to_string(),
    };
    let element = if batch.busy() {
        div()
            .text_style(TextStyle::Caption)
            .text_color(theme::muted())
            .child(format!("{}%", batch.percent().round()))
            .into_any_element()
    } else {
        let analysis = this.analysis.clone();
        Button::new("health-analyse", "Analyse")
            .variant(ButtonVariant::Secondary)
            .disabled(scanning || counts.unanalysed == Some(0))
            .on_click(move |_, _, cx| {
                analysis.update(cx, |analysis, cx| analysis.analyze_missing(cx))
            })
            .into_any_element()
    };
    control(&title, &description, element).also("analyse analysis bpm waveform")
}
