//! Post-update "What's new" modal (`UpdateMessageDialog.tsx`): shows the current version's
//! release notes parsed from `CHANGELOG.md` once after updating, and can be reopened from Help.

use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, DismissEvent, EventEmitter, FocusHandle, Focusable,
    FontWeight, HighlightStyle, IntoElement, KeyDownEvent, ParentElement, Render, ScrollHandle,
    Styled, StyledText, Window,
};
use playhead_model::changelog::{FormattedText, ReleaseNotes, SpanKind};

use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Button, ButtonVariant};

const WIDTH: f32 = 500.0;
const MAX_BODY_HEIGHT: f32 = 440.0;

pub struct ChangelogDialog {
    notes: ReleaseNotes,
    focus: FocusHandle,
    scroll: ScrollHandle,
    on_dismiss: Option<Rc<dyn Fn()>>,
}

impl EventEmitter<DismissEvent> for ChangelogDialog {}

impl Focusable for ChangelogDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ChangelogDialog {
    pub fn new(
        notes: ReleaseNotes,
        on_dismiss: Option<Rc<dyn Fn()>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            notes,
            focus,
            scroll: ScrollHandle::new(),
            on_dismiss,
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        if let Some(callback) = self.on_dismiss.take() {
            callback();
        }
        cx.emit(DismissEvent);
    }
}

fn formatted_text(formatted: &FormattedText) -> StyledText {
    let highlights = formatted.spans.iter().map(|span| {
        let style = match span.kind {
            SpanKind::Bold => HighlightStyle {
                color: Some(theme::ink()),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
            SpanKind::Code => HighlightStyle {
                color: Some(theme::ink()),
                ..Default::default()
            },
        };
        (span.range.clone(), style)
    });
    StyledText::new(formatted.text.clone()).with_highlights(highlights)
}

impl Render for ChangelogDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |this, cx| this.dismiss(cx)).ok();
        });
        let release_url = format!(
            "https://github.com/edinabazi/playhead/releases/tag/v{}",
            self.notes.version
        );
        let buttons: Vec<AnyElement> = vec![
            Button::new("changelog-github", "Release notes")
                .variant(ButtonVariant::Ghost)
                .on_click(move |_, _, cx| cx.open_url(&release_url))
                .into_any_element(),
            Button::new("changelog-close", "Got it")
                .on_click({
                    let close = close.clone();
                    move |_, window, cx| close(window, cx)
                })
                .into_any_element(),
        ];
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(callout) = self.notes.callout.as_ref() {
            rows.push(
                div()
                    .mb(px(theme::SPACE_5))
                    .rounded(px(theme::RADIUS_MD))
                    .border_1()
                    .border_color(theme::hairline())
                    .bg(theme::hover_tint())
                    .px(px(theme::SPACE_5))
                    .py(px(theme::SPACE_4))
                    .text_style(TextStyle::Footnote)
                    .text_color(theme::muted())
                    .child(formatted_text(callout))
                    .into_any_element(),
            );
        }
        for (section_idx, section) in self.notes.sections.iter().enumerate() {
            if !section.heading.is_empty() {
                rows.push(
                    div()
                        .when(section_idx > 0, |el| el.mt(px(theme::SPACE_5)))
                        .mb(px(theme::SPACE_3))
                        .text_style(TextStyle::Footnote)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::ink())
                        .child(section.heading.clone())
                        .into_any_element(),
                );
            }
            for item in &section.items {
                rows.push(
                    div()
                        .mb(px(theme::SPACE_3))
                        .flex()
                        .items_start()
                        .gap(px(theme::SPACE_3))
                        .child(
                            div()
                                .flex_none()
                                .mt(px(7.0))
                                .size(px(4.0))
                                .rounded_full()
                                .bg(theme::faint()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_style(TextStyle::Footnote)
                                .text_color(theme::muted())
                                .child(formatted_text(item)),
                        )
                        .into_any_element(),
                );
            }
        }
        let body = div()
            .mt(px(theme::SPACE_6))
            .border_t_1()
            .border_b_1()
            .border_color(theme::hairline())
            .child(
                div()
                    .id("changelog-body")
                    .max_h(px(MAX_BODY_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .py(px(theme::SPACE_5))
                    .pr(px(theme::SPACE_2))
                    .children(rows),
            );
        let title = format!("What's new in Playhead {}", self.notes.version);
        let panel = div()
            .track_focus(&self.focus)
            .key_context("Dialog")
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "escape" | "enter") {
                    cx.stop_propagation();
                    this.dismiss(cx);
                }
            }))
            .child(modal::header(
                title,
                "Here's what changed in this update.",
                close.clone(),
            ))
            .child(body)
            .child(modal::footer(buttons));
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
