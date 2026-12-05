//! The Library health page: the title over a one-line summary, then one row per check with
//! its count and the button that opens it.

use gpui_kit::{
    div, prelude::*, px, relative, AnyElement, Context, Entity, EventEmitter, IntoElement,
    ParentElement, Render, SharedString, Styled, Window,
};
use playhead_model::health::{plural, HealthCounts};

use crate::stores::analysis::BatchStatus;
use crate::stores::{AnalysisQueue, HealthStore, LibraryStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::{Button, ButtonVariant};

/// What the page asks the app to open.
#[derive(Clone, Copy, Debug)]
pub enum HealthEvent {
    Duplicates,
    MissingFiles,
    LosslessCheck,
}

const TILE: f32 = 36.0;
const BAR_HEIGHT: f32 = 3.0;
const DESCRIPTION_WIDTH: f32 = 420.0;

pub struct HealthPage {
    library: Entity<LibraryStore>,
    health: Entity<HealthStore>,
    analysis: Entity<AnalysisQueue>,
}

impl EventEmitter<HealthEvent> for HealthPage {}

impl HealthPage {
    pub fn new(
        library: Entity<LibraryStore>,
        health: Entity<HealthStore>,
        analysis: Entity<AnalysisQueue>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&health, |_, _, cx| cx.notify()).detach();
        cx.observe(&analysis, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        Self {
            library,
            health,
            analysis,
        }
    }

    fn open(
        &self,
        event: HealthEvent,
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static {
        let page = cx.entity();
        move |_, _, cx| page.update(cx, |_, cx| cx.emit(event))
    }

    fn duplicates(&self, counts: HealthCounts, cx: &mut Context<Self>) -> AnyElement {
        let title = match counts.duplicates {
            None => "Duplicates".to_string(),
            Some(0) => "No duplicates".to_string(),
            Some(n) => plural(n, "set of duplicates", "sets of duplicates"),
        };
        check(
            Icon::Copy,
            title,
            "Copies of the same track. Compare their quality and keep the best".into(),
            None,
            Button::new("health-duplicates", "Review")
                .variant(ButtonVariant::Secondary)
                .on_click(self.open(HealthEvent::Duplicates, cx))
                .into_any_element(),
        )
    }

    fn missing(&self, counts: HealthCounts, cx: &mut Context<Self>) -> AnyElement {
        let title = match counts.missing {
            None => "Missing files".to_string(),
            Some(0) => "No missing files".to_string(),
            Some(n) => plural(n, "missing file", "missing files"),
        };
        check(
            Icon::FolderSearch,
            title,
            "Files that moved or were deleted. Relink them without losing playlists or hot cues"
                .into(),
            None,
            Button::new("health-missing", "Relink")
                .variant(ButtonVariant::Secondary)
                .on_click(self.open(HealthEvent::MissingFiles, cx))
                .into_any_element(),
        )
    }

    fn lossless(&self, counts: HealthCounts, cx: &mut Context<Self>) -> AnyElement {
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
        check(
            Icon::AudioWaveform,
            title,
            description,
            None,
            Button::new("health-lossless", "Check")
                .variant(ButtonVariant::Secondary)
                .on_click(self.open(HealthEvent::LosslessCheck, cx))
                .into_any_element(),
        )
    }

    fn analysis(&self, counts: HealthCounts, cx: &mut Context<Self>) -> AnyElement {
        let batch = self.analysis.read(cx).batch().clone();
        let scanning = self.library.read(cx).scanning();
        let busy = batch.busy();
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
        // While preparing, the bar sits at a third.
        let percent = match batch.status {
            BatchStatus::Preparing => 34.0,
            _ => batch.percent(),
        };
        let control = if busy {
            div()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(format!("{}%", percent.round()))
                .into_any_element()
        } else {
            let analysis = self.analysis.clone();
            Button::new("health-analyse", "Analyse")
                .variant(ButtonVariant::Secondary)
                .disabled(scanning || counts.unanalysed == Some(0))
                .on_click(move |_, _, cx| {
                    analysis.update(cx, |analysis, cx| analysis.analyze_missing(cx))
                })
                .into_any_element()
        };
        check(
            Icon::Gauge,
            title,
            description,
            busy.then_some(percent / 100.0),
            control,
        )
    }
}

/// One check: its tile, its count as the title, what it means, and its button.
fn check(
    glyph: Icon,
    title: String,
    description: String,
    progress: Option<f32>,
    control: AnyElement,
) -> AnyElement {
    let text = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_style(TextStyle::Body)
                .text_color(theme::ink())
                .child(title),
        )
        .child(
            div()
                .max_w(px(DESCRIPTION_WIDTH))
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(description),
        )
        .when_some(progress, |text, fraction| {
            text.child(
                div()
                    .mt(px(theme::SPACE_4))
                    .h(px(BAR_HEIGHT))
                    .w_full()
                    .max_w(px(DESCRIPTION_WIDTH))
                    .rounded(px(theme::RADIUS_FULL))
                    .bg(theme::line_strong())
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded(px(theme::RADIUS_FULL))
                            .bg(theme::ink()),
                    ),
            )
        });
    div()
        .flex()
        .items_center()
        .gap(px(theme::SPACE_6))
        .px(px(theme::SPACE_5))
        .py(px(theme::SPACE_5))
        .child(
            div()
                .size(px(TILE))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme::RADIUS_SM))
                .bg(theme::hover_tint())
                .child(icon(glyph, 16.0, theme::muted())),
        )
        .child(text)
        .child(control)
        .into_any_element()
}

impl Render for HealthPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let health = self.health.read(cx);
        let counts = health.counts();
        let summary: SharedString = if health.counting() && counts.problems().is_none() {
            "Checking…".into()
        } else {
            counts.summary().into()
        };
        let rows = [
            self.duplicates(counts, cx),
            self.missing(counts, cx),
            self.lossless(counts, cx),
            self.analysis(counts, cx),
        ];
        let mut card = div()
            .flex()
            .flex_col()
            .rounded(px(theme::RADIUS_MD))
            .border_1()
            .border_color(theme::hairline())
            .bg(theme::card());
        for (index, row) in rows.into_iter().enumerate() {
            if index > 0 {
                card = card.child(
                    div()
                        .ml(px(theme::SPACE_5 + TILE + theme::SPACE_6))
                        .border_t_1()
                        .border_color(theme::hairline()),
                );
            }
            card = card.child(row);
        }
        div()
            .id("library-health")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pt(px(theme::SPACE_6))
            .pb(px(theme::SPACE_8))
            .child(
                div()
                    .pb(px(theme::SPACE_6))
                    .child(
                        div()
                            .text_style(TextStyle::Title)
                            .text_color(theme::ink())
                            .child("Library health"),
                    )
                    .child(
                        div()
                            .mt(px(theme::SPACE_2))
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
                            .child(summary),
                    ),
            )
            .child(card)
    }
}
