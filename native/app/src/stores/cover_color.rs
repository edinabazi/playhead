//! Finds the color of the playing track's cover while the waveform follows it. `theme::cover`
//! makes it readable. Observers redraw when this notifies.

use std::path::PathBuf;

use gpui_kit::{Context, Entity, Subscription, Task};
use playhead_core::cover_color;
use playhead_core::desktop_colors::Rgb;
use playhead_model::records::LibraryTrack;
use playhead_model::settings::WaveformColor;

use super::{LibraryStore, PlaybackStore};
use crate::theme;

pub struct CoverColorStore {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    /// The cover last looked at, as its track names it. `None` while nothing is followed.
    cover: Option<String>,
    color: Option<Rgb>,
    reading: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl CoverColorStore {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = [
            cx.observe(&library, |this, _, cx| this.follow(cx)),
            cx.observe(&playback, |this, _, cx| this.follow(cx)),
        ];
        let mut this = Self {
            library,
            playback,
            cover: None,
            color: None,
            reading: None,
            _subscriptions: subscriptions,
        };
        this.follow(cx);
        this
    }

    /// Playback notifies several times a second, so this only compares until the cover changes.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let chosen = self
            .library
            .read(cx)
            .shell()
            .settings
            .appearance
            .waveform_color;
        let track = (chosen == Some(WaveformColor::Cover))
            .then(|| self.playback.read(cx).track())
            .flatten();
        let cover = track.and_then(|track| track.artwork.as_ref()?.src.as_deref());
        if cover == self.cover.as_deref() {
            return;
        }
        let file = track
            .and_then(LibraryTrack::artwork_file)
            .map(PathBuf::from);
        self.cover = cover.map(str::to_string);
        // Replacing the task drops the one for a cover that has already gone.
        self.reading = None;
        let Some(file) = file else {
            self.show(None, cx);
            return;
        };
        // The last color stays until the next is known, so the bars never blink to the default.
        let color = cx
            .background_executor()
            .spawn(async move { cover_color::read(&file) });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let color = color.await;
            let _ = this.update(cx, |this, cx| this.show(color, cx));
        }));
    }

    fn show(&mut self, color: Option<Rgb>, cx: &mut Context<Self>) {
        if self.color != color {
            self.color = color;
            theme::cover::offer(color);
            cx.notify();
        }
    }
}
