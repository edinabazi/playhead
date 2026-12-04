//! LED level meters (`meter-model.ts`, `meter-drawing.ts` layout): dB ballistics with peak hold,
//! and the segment layout for a given width.

pub const FLOOR_DB: f64 = -60.0;
pub const RANGE_DB: f64 = 40.0;
const RELEASE_DB_PER_SECOND: f64 = 26.0;
const PEAK_HOLD_SECONDS: f64 = 1.2;
const HOLD_FALL_DB_PER_SECOND: f64 = 20.0;

pub const METER_HEIGHT: f32 = 58.0;
const MAX_PANEL_WIDTH: f32 = 960.0;
const LABEL_COLUMN: f32 = 22.0;
const RIGHT_PADDING: f32 = 12.0;
pub const SEGMENT_HEIGHT: f32 = 9.0;
const ROW_GAP: f32 = 10.0;
pub const SEGMENT_GAP: f32 = 2.0;

pub fn to_db(linear: f64) -> f64 {
    if !linear.is_finite() || linear <= 0.0 {
        return FLOOR_DB;
    }
    (20.0 * linear.log10()).max(FLOOR_DB)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Channel {
    pub level_db: f64,
    pub hold_db: f64,
    pub hold_at: f64,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            level_db: FLOOR_DB,
            hold_db: FLOOR_DB,
            hold_at: 0.0,
        }
    }
}

impl Channel {
    /// Advances by `delta` seconds at time `now`; `peak` is linear, `None` when nothing plays.
    pub fn step(self, peak: Option<f64>, now: f64, delta: f64) -> Self {
        let dt = delta.clamp(0.0, 0.1);
        let peak_db = peak.map_or(FLOOR_DB, to_db);
        let level_db = peak_db
            .max(self.level_db - RELEASE_DB_PER_SECOND * dt)
            .max(FLOOR_DB);
        if level_db >= self.hold_db {
            return Self {
                level_db,
                hold_db: level_db,
                hold_at: now,
            };
        }
        if now - self.hold_at <= PEAK_HOLD_SECONDS {
            return Self { level_db, ..self };
        }
        Self {
            level_db,
            hold_db: (self.hold_db - HOLD_FALL_DB_PER_SECOND * dt).max(FLOOR_DB),
            hold_at: self.hold_at,
        }
    }

    pub fn at_rest(&self) -> bool {
        self.level_db <= -RANGE_DB && self.hold_db <= -RANGE_DB + 1.0
    }

    pub fn lit_segments(&self, count: usize) -> usize {
        let segments = (((self.level_db + RANGE_DB) / RANGE_DB) * count as f64 + 0.5).floor();
        segments.clamp(0.0, count as f64) as usize
    }

    pub fn hold_segment(&self, count: usize) -> Option<usize> {
        if self.hold_db <= -RANGE_DB + 1.0 {
            return None;
        }
        let index = (((self.hold_db + RANGE_DB) / RANGE_DB) * count as f64).floor() - 1.0;
        Some(index.clamp(0.0, count as f64 - 1.0) as usize)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub panel_x: f32,
    pub panel_width: f32,
    pub bar_x: f32,
    pub bar_width: f32,
    pub segment_count: usize,
    pub segment_width: f32,
    pub row_tops: [f32; 2],
}

pub fn layout(width: f32) -> Layout {
    let panel_width = width.min(MAX_PANEL_WIDTH);
    let bar_width = panel_width - LABEL_COLUMN - RIGHT_PADDING;
    let segment_count = ((bar_width / 9.0 / 2.0).round() * 2.0).clamp(24.0, 60.0) as usize;
    Layout {
        panel_x: (width - panel_width) / 2.0,
        panel_width,
        bar_x: (width - panel_width) / 2.0 + LABEL_COLUMN,
        bar_width,
        segment_count,
        segment_width: (bar_width - SEGMENT_GAP * (segment_count as f32 - 1.0))
            / segment_count as f32,
        row_tops: [
            METER_HEIGHT / 2.0 - SEGMENT_HEIGHT - ROW_GAP,
            METER_HEIGHT / 2.0 + ROW_GAP,
        ],
    }
}

impl Layout {
    pub fn segment_x(&self, index: usize) -> f32 {
        self.bar_x + index as f32 * (self.segment_width + SEGMENT_GAP)
    }

    /// The dB marks printed between the rows, and where each sits.
    pub fn scale(&self) -> Vec<(i32, f32)> {
        let marks: &[i32] = if self.bar_width >= 360.0 {
            &[-40, -30, -20, -10, -6, -3, 0]
        } else {
            &[-40, -20, -10, -3, 0]
        };
        marks
            .iter()
            .map(|&db| {
                (
                    db,
                    self.bar_x + ((db as f32 + RANGE_DB as f32) / RANGE_DB as f32) * self.bar_width,
                )
            })
            .collect()
    }
}

/// Green below -9 dB, yellow to -3 dB, red above (as RGB).
pub fn segment_color(index: usize, count: usize) -> u32 {
    let segment_db = -RANGE_DB + ((index + 1) as f64 * RANGE_DB) / count as f64;
    if segment_db > -3.0 {
        0xff3b30
    } else if segment_db > -9.0 {
        0xffd60a
    } else {
        0x34d17a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ballistics_hold_then_fall() {
        let loud = Channel::default().step(Some(1.0), 0.0, 0.016);
        assert_eq!(loud.level_db, 0.0);
        assert_eq!(loud.lit_segments(40), 40);
        let held = loud.step(None, 1.0, 0.1);
        assert_eq!(held.hold_db, 0.0);
        assert!(held.level_db < 0.0);
        let falling = held.step(None, 2.0, 0.1);
        assert!(falling.hold_db < 0.0);
        assert_eq!(layout(400.0).segment_count, 40);
        assert_eq!(layout(900.0).segment_count, 60);
        assert_eq!(segment_color(39, 40), 0xff3b30);
    }
}
