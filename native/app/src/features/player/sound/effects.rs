//! The Sound panel's two switches after the equalizer: headphone crossfeed and volume boost.

use gpui_kit::{px, Context, IntoElement, ParentElement, Styled};

use super::{parts, SoundPanel};
use crate::theme;
use crate::widgets::Switch;

impl SoundPanel {
    pub(super) fn effects_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (crossfeed, boost) = {
            let playback = &self.library.read(cx).shell().settings.playback;
            (playback.crossfeed_enabled, playback.volume_boost_enabled)
        };
        parts::section()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_6))
            .child(parts::switch_row(
                "Headphone crossfeed",
                "Blends a little of each side into the other, so headphones sound less wide",
                Switch::new("headphone-crossfeed")
                    .checked(crossfeed)
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.playback.update(cx, |playback, cx| {
                            playback.edit_settings(cx, |s| s.crossfeed_enabled = checked)
                        });
                    })),
            ))
            .child(parts::switch_row(
                "Volume boost",
                "Up to 200%, with a limiter on the peaks",
                Switch::new("volume-boost")
                    .checked(boost)
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.playback.update(cx, |playback, cx| {
                            playback.edit_settings(cx, |s| s.volume_boost_enabled = checked)
                        });
                    })),
            ))
    }
}
