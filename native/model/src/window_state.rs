//! The saved window frame, shared with Electron through `window-state.json`.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Electron's default window size.
pub const DEFAULT_WIDTH: f64 = 980.0;
pub const DEFAULT_HEIGHT: f64 = 980.0;
/// Electron's `minimumWindowSize`.
pub const MIN_WIDTH: f64 = 720.0;
pub const MIN_HEIGHT: f64 = 560.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub maximized: bool,
}

/// A display's usable area, in the same screen points the window frame uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkArea {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl WindowState {
    pub fn read(path: &Path) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        let state: Self = serde_json::from_str(&raw).ok()?;
        state.is_valid().then_some(state)
    }

    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string(self).map_err(std::io::Error::other)?;
        playhead_core::artwork::write_atomically(path, json.as_bytes())
    }

    fn is_valid(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite())
            && self.width >= MIN_WIDTH
            && self.height >= MIN_HEIGHT
    }

    fn overlaps(&self, area: &WorkArea) -> bool {
        self.x < area.x + area.width
            && self.x + self.width > area.x
            && self.y < area.y + area.height
            && self.y + self.height > area.y
    }

    /// Mirrors Electron's `readWindowState`: keep the frame on a display it overlaps (or the
    /// primary one), shrink it to fit, and pull it back inside the work area.
    pub fn fit_to(&self, areas: &[WorkArea], primary: WorkArea) -> Self {
        let area = areas
            .iter()
            .find(|area| self.overlaps(area))
            .copied()
            .unwrap_or(primary);
        let width = self.width.round().min(area.width).max(MIN_WIDTH);
        let height = self.height.round().min(area.height).max(MIN_HEIGHT);
        let x = self.x.round().min(area.x + area.width - width).max(area.x);
        let y = self
            .y
            .round()
            .min(area.y + area.height - height)
            .max(area.y);
        Self {
            x,
            y,
            width,
            height,
            maximized: self.maximized,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: WorkArea = WorkArea {
        x: 0.0,
        y: 25.0,
        width: 1440.0,
        height: 875.0,
    };

    #[test]
    fn reads_electron_window_state() {
        let state: WindowState =
            serde_json::from_str(r#"{"x":553,"y":39,"width":980,"height":980,"maximized":false}"#)
                .unwrap();
        assert_eq!(state.width, 980.0);
        assert!(!state.maximized);
    }

    #[test]
    fn rejects_frames_below_the_minimum_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window-state.json");
        fs::write(&path, r#"{"x":0,"y":0,"width":200,"height":980}"#).unwrap();
        assert_eq!(WindowState::read(&path), None);
    }

    #[test]
    fn shrinks_and_moves_frames_into_the_work_area() {
        let state = WindowState {
            x: 1000.0,
            y: 0.0,
            width: 980.0,
            height: 980.0,
            maximized: false,
        };
        let fitted = state.fit_to(&[AREA], AREA);
        assert_eq!(fitted.height, 875.0);
        assert_eq!(fitted.y, 25.0);
        assert_eq!(fitted.x, 1440.0 - 980.0);
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window-state.json");
        let state = WindowState {
            x: 10.0,
            y: 40.0,
            width: 980.0,
            height: 760.0,
            maximized: false,
        };
        state.write(&path).unwrap();
        assert_eq!(WindowState::read(&path), Some(state));
    }
}
