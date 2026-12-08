//! The toasts on screen (`sonner` with `action-toasts.tsx`): a short stack that clears itself.

use std::time::Duration;

use gpui_kit::{Context, Task};
use playhead_model::actions::Tone;
use playhead_model::records::LibraryTrack;

use crate::theme;

const SIMPLE: Duration = Duration::from_millis(2200);
const RICH: Duration = Duration::from_millis(2600);
/// Sonner shows three at a time.
const VISIBLE: usize = 3;
/// One 60 Hz frame beyond `theme::curves::quick()` so the final `opacity(0)` frame paints before
/// the toast is dropped.
const EXIT_FRAME_PAD: Duration = Duration::from_millis(16);

fn exit_duration() -> Duration {
    Duration::from_secs_f64(theme::curves::quick().length(0.0)) + EXIT_FRAME_PAD
}

#[derive(Clone)]
pub enum ToastKind {
    Message {
        text: String,
        tone: Tone,
    },
    /// "Added to Loved" with the track's cover, title and artist (or a detail line).
    Track {
        action: String,
        track: Box<LibraryTrack>,
        detail: Option<String>,
    },
    /// "Folder added" with the folder's initial, its name and how many tracks were scanned.
    Folder {
        name: String,
        tracks: usize,
    },
}

pub struct ToastItem {
    pub id: u64,
    pub kind: ToastKind,
    pub exiting: bool,
}

#[derive(Default)]
pub struct ToastStore {
    items: Vec<ToastItem>,
    next_id: u64,
    timers: Vec<(u64, Task<()>)>,
}

impl ToastStore {
    pub fn items(&self) -> &[ToastItem] {
        &self.items
    }

    pub fn message(&mut self, text: impl Into<String>, tone: Tone, cx: &mut Context<Self>) {
        self.push(
            ToastKind::Message {
                text: text.into(),
                tone,
            },
            cx,
        );
    }

    pub fn push(&mut self, kind: ToastKind, cx: &mut Context<Self>) {
        let id = self.next_id;
        self.next_id += 1;
        let duration = match kind {
            ToastKind::Message { .. } => SIMPLE,
            ToastKind::Track { .. } | ToastKind::Folder { .. } => RICH,
        };
        self.items.push(ToastItem {
            id,
            kind,
            exiting: false,
        });
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            let _ = this.update(cx, |this, cx| this.dismiss(id, cx));
        });
        self.timers.push((id, timer));

        // Keep at most `VISIBLE` live toasts; push older ones into their exit transition.
        let overflow = self
            .items
            .iter()
            .filter(|item| !item.exiting)
            .count()
            .saturating_sub(VISIBLE);
        if overflow > 0 {
            let to_dismiss: Vec<u64> = self
                .items
                .iter()
                .filter(|item| !item.exiting)
                .take(overflow)
                .map(|item| item.id)
                .collect();
            for old_id in to_dismiss {
                self.dismiss(old_id, cx);
            }
        }
        cx.notify();
    }

    pub fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        if crate::widgets::motion::reduced(cx) {
            self.remove(id, cx);
            return;
        }
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return;
        };
        if item.exiting {
            return;
        }
        item.exiting = true;
        self.timers.retain(|(timer, _)| *timer != id);
        let delay = exit_duration();
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| this.remove(id, cx));
        });
        self.timers.push((id, timer));
        cx.notify();
    }

    fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        self.items.retain(|item| item.id != id);
        self.timers.retain(|(timer, _)| *timer != id);
        cx.notify();
    }
}
