//! Text formatting shared by views.

/// `3:07`; minutes keep counting past an hour (`63:03`), like the renderer's `formatTime`.
pub fn duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0:00".into();
    }
    let total = seconds.floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// `42 tracks · 2 hr 13 min` style summary for list headers.
pub fn long_duration(seconds: f64) -> String {
    let minutes = (seconds.max(0.0) / 60.0).round() as u64;
    let (hours, minutes) = (minutes / 60, minutes % 60);
    match (hours, minutes) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} hr"),
        (h, m) => format!("{h} hr {m} min"),
    }
}

/// `1 track`, `12 tracks`.
pub fn count(count: u64, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations() {
        assert_eq!(duration(187.4), "3:07");
        assert_eq!(duration(3783.0), "63:03");
        assert_eq!(long_duration(8000.0), "2 hr 13 min");
        assert_eq!(count(1, "track", "tracks"), "1 track");
    }
}
