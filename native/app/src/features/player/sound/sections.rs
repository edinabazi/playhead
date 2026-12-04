//! The Sound panel's volume boost and speed rows.

use gpui_kit::{div, px, Context, IntoElement, ParentElement, Styled};

use super::{parts, SoundPanel, NORMAL_RATE, RATES};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::segmented::{self, Segmented};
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
        parts::section()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme::SPACE_6))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(parts::heading("Volume boost"))
                    .child(parts::note("Up to 200 %, with a limiter on the peaks")),
            )
            .child(
                Switch::new("volume-boost")
                    .checked(boost)
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.playback.update(cx, |playback, cx| {
                            playback.edit_settings(cx, |settings| {
                                settings.volume_boost_enabled = checked
                            })
                        });
                    })),
            )
    }

    /// `width` is the panel's inside width, which the speeds share equally.
    pub(super) fn speed_section(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = &self.library.read(cx).shell().settings.playback;
        let (rate, pitch) = (settings.playback_rate, settings.preserve_pitch);
        let selected = RATES
            .iter()
            .position(|option| (rate - option).abs() < 1e-9)
            .unwrap_or(NORMAL_RATE);
        let playback = self.playback.clone();
        let segment = (width - 2.0 * segmented::INSET) / RATES.len() as f32;
        parts::section()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme::SPACE_6))
                    .child(parts::heading("Speed"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_3))
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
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
                div().mt(px(theme::SPACE_5)).child(
                    Segmented::new("speed", segment)
                        .options(RATES.iter().map(|option| format!("{option}×")))
                        .selected(selected)
                        .on_change(move |index, _, cx| {
                            let option = RATES[index];
                            playback.update(cx, |playback, cx| {
                                playback
                                    .edit_settings(cx, |settings| settings.playback_rate = option)
                            })
                        }),
                ),
            )
    }
}
