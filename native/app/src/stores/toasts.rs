//! The toasts on screen (`sonner` with `action-toasts.tsx`): a short stack that clears itself.

use std::time::Duration;

use gpui_kit::{Context, Task};
use playhead_model::actions::Tone;
use playhead_model::records::LibraryTrack;

const SIMPLE: Duration = Duration::from_millis(2200);
const RICH: Duration = Duration::from_millis(2600);
/// Sonner shows three at a time.
const VISIBLE: usize = 3;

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
}

#[derive(Default)]
pub struct ToastStore {
    items: Vec<ToastItem>,
    next_id: u64,
    timers: Vec<(u64, Task<()>)>,
}

impl ToastStore {
    pub fn items(&self) -> &[ToastItem] {
        let start = self.items.len().saturating_sub(VISIBLE);
        &self.items[start..]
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
        self.items.push(ToastItem { id, kind });
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            let _ = this.update(cx, |this, cx| this.dismiss(id, cx));
        });
        self.timers.push((id, timer));
        cx.notify();
    }

    pub fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        self.items.retain(|item| item.id != id);
        self.timers.retain(|(timer, _)| *timer != id);
        cx.notify();
    }
}
