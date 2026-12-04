//! The Sound panel's volume boost and speed rows.

use gpui_kit::{div, prelude::*, px, Context, FontWeight, IntoElement, ParentElement, Styled};

use super::{parts, SoundPanel, RATES};
use crate::theme;
use crate::widgets::Switch;

impl SoundPanel {
    pub(super) fn boost_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let boost = self
            .library
            .read(cx)
            .shell()
            .settings
            .playback
            .volume_boost_enabled;
        div()
            .mt(px(16.0))
            .pt(px(12.0))
            .border_t_1()
            .border_color(theme::white(0.08))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(div().flex_1().min_w_0().child(parts::heading("Volume boost", 13.0)).child(parts::note(
                "Lets volume go up to 200% and lifts quiet tracks when normalizing. A limiter controls output peaks.",
            )))
            .child(Switch::new("volume-boost").checked(boost).on_change(cx.listener(|this, checked: &bool, _, cx| {
                let checked = *checked;
                this.playback.update(cx, |playback, cx| playback.edit_settings(cx, |settings| settings.volume_boost_enabled = checked));
            })))
    }

    pub(super) fn speed_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = &self.library.read(cx).shell().settings.playback;
        let (rate, pitch) = (settings.playback_rate, settings.preserve_pitch);
        let rates = RATES.iter().enumerate().map(|(index, &option)| {
            parts::segment(
                ("speed", index),
                format!("{option}×"),
                (rate - option).abs() < 1e-9,
                28.0,
            )
            .flex_1()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.playback.update(cx, |playback, cx| {
                    playback.edit_settings(cx, |settings| settings.playback_rate = option)
                })
            }))
        });
        div()
            .mt(px(16.0))
            .pt(px(12.0))
            .border_t_1()
            .border_color(theme::white(0.08))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.0))
                    .child(parts::heading("Speed", 13.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::text_secondary())
                            .child("Keep pitch")
                            .child(Switch::new("keep-pitch").checked(pitch).on_change(
                                cx.listener(|this, checked: &bool, _, cx| {
                                    let checked = *checked;
                                    this.playback.update(cx, |playback, cx| {
                                        playback.edit_settings(cx, |settings| {
                                            settings.preserve_pitch = checked
                                        })
                                    });
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .mt(px(8.0))
                    .flex()
                    .rounded_full()
                    .bg(theme::white(0.06))
                    .p(px(4.0))
                    .children(rates),
            )
    }
}
