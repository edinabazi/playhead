//! Remembers the track the player's top row last showed, so that on a change the old cover and
//! title can play their exits while the new ones enter (`TrackSwap`). Nothing animates on first
//! paint (`initial={false}`).

use gpui_kit::{App, ElementId, Window};
use playhead_model::motion::track_swap::TrackSwap;
use playhead_model::records::LibraryTrack;

use crate::widgets::motion;

#[derive(Clone, Default)]
pub struct Shown {
    pub track: Option<LibraryTrack>,
    /// Names of the tags holding the track.
    pub tags: Vec<String>,
}

impl Shown {
    fn key(&self) -> Option<&str> {
        self.track.as_ref().map(|track| track.id.as_str())
    }
}

#[derive(Clone)]
struct SwapState {
    current: Shown,
    previous: Option<Shown>,
    swap: Option<TrackSwap>,
}

/// One frame of the top row: what to show, what is leaving, and how far the swap has got.
pub struct Frame {
    pub current: Shown,
    pub previous: Option<Shown>,
    pub swap: Option<TrackSwap>,
    pub now: f64,
}

pub fn frame(shown: Shown, window: &mut Window, cx: &mut App) -> Frame {
    let initial = shown.clone();
    let state = window.use_keyed_state(ElementId::Name("now-playing".into()), cx, |_, _| {
        SwapState {
            current: initial,
            previous: None,
            swap: None,
        }
    });
    let now = motion::now();
    let reduced = motion::reduced(cx);
    let state = state.update(cx, |state, _| {
        if state.current.key() != shown.key() {
            if reduced {
                state.current = shown;
                state.previous = None;
                state.swap = None;
            } else {
                let old = std::mem::replace(&mut state.current, shown);
                state.previous = Some(old);
                state.swap = Some(TrackSwap::start(now, false));
            }
        } else {
            state.current = shown;
        }
        if reduced || state.swap.as_ref().is_some_and(|swap| swap.is_done(now)) {
            state.swap = None;
            state.previous = None;
        }
        state.clone()
    });
    if state.swap.is_some() {
        window.request_animation_frame();
    }
    Frame {
        current: state.current,
        previous: state.previous,
        swap: state.swap,
        now,
    }
}
