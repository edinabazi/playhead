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

impl SwapState {
    fn advance(&mut self, shown: Shown, changed_at: Option<f64>, now: f64, reduced: bool) -> Frame {
        if self.current.key() != shown.key() {
            let swap = changed_at
                .filter(|_| !reduced)
                .map(|start| TrackSwap::start(start.min(now), false))
                .filter(|swap| !swap.is_done(now));
            if let Some(swap) = swap {
                let old = std::mem::replace(&mut self.current, shown);
                self.previous = Some(old);
                self.swap = Some(swap);
            } else {
                self.current = shown;
                self.previous = None;
                self.swap = None;
            }
        } else {
            self.current = shown;
        }
        if reduced || self.swap.as_ref().is_some_and(|swap| swap.is_done(now)) {
            self.swap = None;
            self.previous = None;
        }
        Frame {
            current: self.current.clone(),
            previous: self.previous.clone(),
            swap: self.swap.clone(),
            now,
        }
    }
}

pub fn frame(shown: Shown, changed_at: Option<f64>, window: &mut Window, cx: &mut App) -> Frame {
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
    let frame = state.update(cx, |state, _| {
        state.advance(shown, changed_at, now, reduced)
    });
    if frame.swap.is_some() {
        window.request_animation_frame();
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(id: &str) -> Shown {
        Shown {
            track: Some(LibraryTrack {
                id: id.into(),
                ..Default::default()
            }),
            tags: Vec::new(),
        }
    }

    #[test]
    fn fresh_track_change_animates_swap() {
        let mut state = SwapState {
            current: shown("a"),
            previous: None,
            swap: None,
        };
        let frame = state.advance(shown("b"), Some(10.0), 10.01, false);
        assert!(frame.swap.is_some());
        assert_eq!(frame.previous.as_ref().and_then(|s| s.key()), Some("a"));
        assert_eq!(frame.current.key(), Some("b"));
    }

    #[test]
    fn rapid_skips_clear_the_previous_cover_and_show_the_latest_track() {
        let mut state = SwapState {
            current: shown("a"),
            previous: None,
            swap: None,
        };
        state.advance(shown("b"), Some(1.0), 1.01, false);
        let frame = state.advance(shown("c"), None, 1.1, false);
        assert_eq!(frame.current.key(), Some("c"));
        assert!(frame.swap.is_none() && frame.previous.is_none());
        assert!(state
            .advance(shown("d"), Some(3.0), 3.01, false)
            .swap
            .is_some());
    }

    #[test]
    fn stale_track_change_while_window_hidden_skips_swap() {
        let mut state = SwapState {
            current: shown("a"),
            previous: None,
            swap: None,
        };
        let frame = state.advance(shown("b"), Some(10.0), 40.0, false);
        assert!(frame.swap.is_none());
        assert!(frame.previous.is_none());
        assert_eq!(frame.current.key(), Some("b"));
    }
}
