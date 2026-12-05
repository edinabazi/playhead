//! The Spectrogram window for one file (the view people open Spek for). The file is read in the
//! background, with progress, and drawn as an image; a "lossless" file also gets the lossless
//! check's verdict, with its cutoff marked on the picture.

mod labels;
mod view;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, RenderImage, Task, Window,
};
use playhead_core::lossless_check::Verdict;
use playhead_core::spectrogram::{self, colour, Spectrogram, BINS};
use playhead_model::records::LibraryTrack;

use super::lossless;
use crate::stores::LibraryStore;

/// Columns drawn across the track: about one per pixel of the window.
const COLUMNS: usize = 1_200;
/// Rows in the dB legend's image.
const LEGEND_STEPS: u32 = 256;
/// How often the progress line is redrawn while the file is read.
const TICK: Duration = Duration::from_millis(120);

/// A drawn file, ready for the view.
pub(super) struct Picture {
    image: Arc<RenderImage>,
    nyquist_hz: f64,
    duration: f64,
    sample_rate: u32,
    bits: Option<u8>,
    channels: usize,
}

pub(super) enum State {
    Reading,
    Ready(Picture),
    Failed(String),
}

pub struct SpectrogramDialog {
    track: LibraryTrack,
    state: State,
    legend: Arc<RenderImage>,
    /// The lossless check's verdict, when it flags the file.
    verdict: Option<Verdict>,
    progress: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
    focus: FocusHandle,
    _tasks: Vec<Task<()>>,
}

impl EventEmitter<DismissEvent> for SpectrogramDialog {}

impl Focusable for SpectrogramDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Drop for SpectrogramDialog {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn render_image(width: u32, height: u32, bgra: Vec<u8>) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// The dB scale as a one-pixel-wide image, loudest on top.
fn legend() -> Arc<RenderImage> {
    let bgra = (0..LEGEND_STEPS)
        .flat_map(|row| {
            let [r, g, b] = colour(1.0 - row as f32 / (LEGEND_STEPS - 1) as f32);
            [b, g, r, 255]
        })
        .collect();
    render_image(1, LEGEND_STEPS, bgra).expect("the legend's size matches its pixels")
}

fn picture(drawn: Spectrogram) -> Result<Picture, String> {
    let image = render_image(drawn.columns as u32, BINS as u32, drawn.pixels_bgra())
        .ok_or("the picture couldn't be built")?;
    Ok(Picture {
        image,
        nyquist_hz: drawn.nyquist_hz(),
        duration: drawn.duration,
        sample_rate: drawn.sample_rate,
        bits: drawn.bits_per_sample,
        channels: drawn.channels,
    })
}

impl SpectrogramDialog {
    pub fn new(
        library: &Entity<LibraryStore>,
        track: LibraryTrack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let directory = library.read(cx).paths().bpm();
        let mut this = Self {
            track,
            state: State::Reading,
            legend: legend(),
            verdict: None,
            progress: Arc::new(AtomicU32::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            focus,
            _tasks: Vec::new(),
        };
        this.draw(cx);
        this.check(directory, cx);
        this.tick(cx);
        this
    }

    fn draw(&mut self, cx: &mut Context<Self>) {
        let path = PathBuf::from(&self.track.path);
        let (cancel, progress) = (self.cancel.clone(), self.progress.clone());
        self._tasks.push(cx.spawn(async move |this, cx| {
            let drawn = cx
                .background_executor()
                .spawn(async move {
                    spectrogram::render(&path, COLUMNS, &cancel, &progress)
                        .map_err(|error| error.to_string())
                        .and_then(picture)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.state = match drawn {
                    Ok(picture) => State::Ready(picture),
                    Err(error) => State::Failed(error),
                };
                cx.notify();
            });
        }));
    }

    /// The lossless check, for files that claim to be lossless (usually already cached).
    fn check(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        if !lossless::worth_checking(&self.track) {
            return;
        }
        let (track, cancel) = (self.track.clone(), self.cancel.clone());
        self._tasks.push(cx.spawn(async move |this, cx| {
            let verdict = cx
                .background_executor()
                .spawn(async move { lossless::verdict_for(&directory, &track, &cancel) })
                .await;
            if let Ok(verdict) = verdict {
                if lossless::suspect(verdict) {
                    let _ = this.update(cx, |this, cx| {
                        this.verdict = Some(verdict);
                        cx.notify();
                    });
                }
            }
        }));
    }

    /// Redraws the progress line until the picture is ready.
    fn tick(&mut self, cx: &mut Context<Self>) {
        self._tasks.push(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(TICK).await;
            let reading = this.update(cx, |this, cx| {
                cx.notify();
                matches!(this.state, State::Reading)
            });
            if !matches!(reading, Ok(true)) {
                return;
            }
        }));
    }

    fn percent(&self) -> u32 {
        self.progress.load(Ordering::Relaxed) / 10
    }
}
