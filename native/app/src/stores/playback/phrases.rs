//! Jumping and looping by bars (`[` `]` `O` `-` `=`), from the playing track's BPM.

use gpui_kit::Context;
use playhead_model::actions::Tone;
use playhead_model::phrase;

use super::PlaybackStore;

impl PlaybackStore {
    fn track_length(&self) -> f64 {
        self.status()
            .duration
            .max(self.track.as_ref().map_or(0.0, |track| track.duration))
    }

    /// One bar of the playing track, or a toast saying why there isn't one.
    fn bar_or_explain(&self, cx: &mut Context<Self>) -> Option<f64> {
        let track = self.track.as_ref()?;
        let bar = phrase::bar_seconds(track.bpm);
        if bar.is_none() {
            self.library.update(cx, |library, cx| {
                library.toast(
                    "This track has no BPM yet, so it can't move by bars".into(),
                    Tone::Info,
                    cx,
                )
            });
        }
        bar
    }

    /// `[` / `]` (16 with ⌥): jumps `bars` from the playhead. Inside a loop, the loop moves too,
    /// the way a CDJ's beat jump carries it.
    pub fn jump_bars(&mut self, bars: f64, cx: &mut Context<Self>) {
        let Some(bar) = self.bar_or_explain(cx) else {
            return;
        };
        let (position, duration) = (self.status().position, self.track_length());
        let Some(target) = phrase::jump(position, bars, bar, duration) else {
            return;
        };
        if let Some(section) = self
            .section
            .filter(|s| (s.start..=s.end).contains(&position))
        {
            let Some(moved) = phrase::shifted(section, target - position, duration) else {
                return;
            };
            self.set_section(Some(moved), cx);
        }
        self.seek_to(target, cx);
    }

    /// `O`: a loop from the playhead as long as Settings › DJ says (four bars to start), or
    /// off when one is playing.
    pub fn toggle_bar_loop(&mut self, cx: &mut Context<Self>) {
        if self.section.is_some() {
            self.set_section(None, cx);
            return;
        }
        let Some(bar) = self.bar_or_explain(cx) else {
            return;
        };
        let (position, duration) = (self.status().position, self.track_length());
        let bars = self.library.read(cx).shell().settings.dj.loop_bars;
        let section = phrase::bar_loop(position, bars, bar, duration);
        self.set_section(section, cx);
    }

    /// `-` / `=`: halves or doubles the loop, keeping its start.
    pub fn resize_loop(&mut self, factor: f64, cx: &mut Context<Self>) {
        let Some(section) = self.section else { return };
        let bar = self
            .track
            .as_ref()
            .and_then(|track| phrase::bar_seconds(track.bpm));
        if let Some(next) = phrase::resized(section, factor, bar, self.track_length()) {
            self.set_section(Some(next), cx);
        }
    }

    /// The loop's length in bars, for its label.
    pub fn section_bars(&self) -> Option<String> {
        let section = self.section?;
        let bar = phrase::bar_seconds(self.track.as_ref()?.bpm)?;
        Some(phrase::bars_label(section.end - section.start, bar))
    }
}
