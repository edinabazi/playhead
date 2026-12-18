//! A selection wash that travels: one pill under the selected row of a list. When the selection
//! moves to another row the pill glides there; when the layout moves under the same row (a group
//! opening above it, the list scrolling) it follows without animating; when no row is selected it
//! fades where it is.

use super::{Animated, Rect, Transition};

#[derive(Clone, Debug)]
pub struct Selection {
    key: Option<String>,
    left: Animated,
    top: Animated,
    width: Animated,
    height: Animated,
    opacity: Animated,
    travel: Transition,
    fade: Transition,
}

impl Selection {
    /// `travel` moves the pill between rows; `fade` brings it in and out.
    pub fn new(travel: Transition, fade: Transition) -> Self {
        Self {
            key: None,
            left: Animated::new(0.0, travel),
            top: Animated::new(0.0, travel),
            width: Animated::new(0.0, travel),
            height: Animated::new(0.0, travel),
            opacity: Animated::new(0.0, fade),
            travel,
            fade,
        }
    }

    fn values(&mut self) -> [&mut Animated; 4] {
        [
            &mut self.left,
            &mut self.top,
            &mut self.width,
            &mut self.height,
        ]
    }

    fn place(&mut self, rect: Rect) {
        let edges = [rect.left, rect.top, rect.width, rect.height];
        for (value, edge) in self.values().into_iter().zip(edges) {
            value.set(edge);
        }
    }

    fn target(&self) -> Rect {
        Rect {
            left: self.left.target(),
            top: self.top.target(),
            width: self.width.target(),
            height: self.height.target(),
        }
    }

    /// The selected row is `row` (its key and where it is), or there is none. Under Reduce
    /// motion the pill snaps straight to the row without gliding or fading.
    pub fn track(&mut self, row: Option<(&str, Rect)>, now: f64, reduced: bool) {
        if reduced {
            match row {
                None => {
                    self.key = None;
                    self.opacity.set(0.0);
                }
                Some((key, rect)) => {
                    self.place(rect);
                    self.opacity.set(1.0);
                    self.key = Some(key.to_string());
                }
            }
            return;
        }
        let (fade, travel) = (self.fade, self.travel);
        match row {
            None => {
                self.key = None;
                self.opacity.animate_with(0.0, now, fade);
            }
            Some((key, rect)) => {
                let shown = self.opacity.target() > 0.0;
                match self.key.as_deref() {
                    // The same row, where the pill is headed: carry on.
                    Some(current) if current == key && self.target() == rect => {}
                    // The same row moved with the layout: follow it.
                    Some(current) if current == key => self.place(rect),
                    // Another row while the pill shows: travel to it.
                    Some(_) if shown => {
                        let edges = [rect.left, rect.top, rect.width, rect.height];
                        for (value, edge) in self.values().into_iter().zip(edges) {
                            value.animate_with(edge, now, travel);
                        }
                    }
                    // Nothing was selected: appear at the row.
                    _ => {
                        self.place(rect);
                        self.opacity.animate_with(1.0, now, fade);
                    }
                }
                self.key = Some(key.to_string());
            }
        }
    }

    /// Where to draw the pill and how opaque, or `None` once it has faded out.
    pub fn frame(&self, now: f64) -> Option<(Rect, f64)> {
        let opacity = self.opacity.value(now);
        (opacity > 0.0).then(|| {
            let rect = Rect {
                left: self.left.value(now),
                top: self.top.value(now),
                width: self.width.value(now),
                height: self.height.value(now),
            };
            (rect, opacity)
        })
    }

    pub fn is_animating(&self, now: f64) -> bool {
        [
            &self.left,
            &self.top,
            &self.width,
            &self.height,
            &self.opacity,
        ]
        .iter()
        .any(|value| !value.is_done(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::CubicBezier;

    fn selection() -> Selection {
        Selection::new(
            Transition::tween(0.36, CubicBezier::EASE_OUT),
            Transition::tween(0.14, CubicBezier::EASE_OUT),
        )
    }

    fn row(top: f64) -> Rect {
        Rect {
            left: 10.0,
            top,
            width: 216.0,
            height: 40.0,
        }
    }

    #[test]
    fn fades_in_at_the_first_row() {
        let mut pill = selection();
        pill.track(Some(("tracks", row(80.0))), 0.0, false);
        assert_eq!(pill.frame(0.0), None);
        assert_eq!(pill.frame(0.2), Some((row(80.0), 1.0)));
    }

    #[test]
    fn travels_to_another_row() {
        let mut pill = selection();
        pill.track(Some(("tracks", row(80.0))), 0.0, false);
        pill.track(Some(("albums", row(40.0))), 1.0, false);
        // Each frame reports the row again; the pill keeps travelling.
        pill.track(Some(("albums", row(40.0))), 1.05, false);
        let (midway, _) = pill.frame(1.1).unwrap_or_default();
        assert!(midway.top < 80.0 && midway.top > 40.0);
        assert_eq!(pill.frame(1.4), Some((row(40.0), 1.0)));
    }

    #[test]
    fn follows_its_row_without_animating() {
        let mut pill = selection();
        pill.track(Some(("tracks", row(80.0))), 0.0, false);
        pill.track(Some(("tracks", row(120.0))), 1.0, false);
        assert_eq!(pill.frame(1.0), Some((row(120.0), 1.0)));
        assert!(!pill.is_animating(1.0));
    }

    #[test]
    fn fades_out_where_it_is() {
        let mut pill = selection();
        pill.track(Some(("tracks", row(80.0))), 0.0, false);
        pill.track(None, 1.0, false);
        let (rect, opacity) = pill.frame(1.05).unwrap_or_default();
        assert_eq!(rect, row(80.0));
        assert!(opacity < 1.0);
        assert_eq!(pill.frame(1.2), None);
        // Selecting again brings it back at the new row, without travelling.
        pill.track(Some(("albums", row(40.0))), 2.0, false);
        assert_eq!(pill.frame(2.2), Some((row(40.0), 1.0)));
    }

    #[test]
    fn reduced_motion_snaps_without_gliding_or_fading() {
        let mut pill = selection();
        pill.track(Some(("tracks", row(80.0))), 0.0, true);
        assert_eq!(pill.frame(0.0), Some((row(80.0), 1.0)));
        assert!(!pill.is_animating(0.0));
        pill.track(Some(("albums", row(40.0))), 1.0, true);
        assert_eq!(pill.frame(1.0), Some((row(40.0), 1.0)));
        assert!(!pill.is_animating(1.0));
        pill.track(None, 2.0, true);
        assert_eq!(pill.frame(2.0), None);
        assert!(!pill.is_animating(2.0));
    }
}
