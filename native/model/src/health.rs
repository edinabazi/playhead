//! What the Library health page counts, and the one line that sums it up.

/// Each count is `None` until it has been worked out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HealthCounts {
    /// Sets of tracks that look like copies of each other.
    pub duplicates: Option<usize>,
    /// Tracks whose file is no longer where the library says.
    pub missing: Option<usize>,
    /// Lossless files already checked and found to come from a lossy source.
    pub suspect: Option<usize>,
    /// Lossless files not checked yet.
    pub unchecked: Option<usize>,
    /// Local tracks without a waveform or a BPM.
    pub unanalysed: Option<usize>,
}

impl HealthCounts {
    /// The problems worth a look: duplicates, missing files and suspect lossless files.
    pub fn problems(&self) -> Option<usize> {
        Some(self.duplicates? + self.missing? + self.suspect?)
    }

    /// "12 duplicates · 3 missing · 5 suspect", leaving out what is zero; "All clear" when
    /// everything is; "Checking…" until the counts are in.
    pub fn summary(&self) -> String {
        let (Some(duplicates), Some(missing), Some(suspect)) =
            (self.duplicates, self.missing, self.suspect)
        else {
            return "Checking…".into();
        };
        let parts: Vec<String> = [
            (duplicates, plural(duplicates, "duplicate", "duplicates")),
            (missing, format!("{missing} missing")),
            (suspect, format!("{suspect} suspect")),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(_, words)| words)
        .collect();
        if parts.is_empty() {
            "All clear".into()
        } else {
            parts.join(" · ")
        }
    }
}

/// "1 track", "3 tracks".
pub fn plural(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_up_what_needs_a_look() {
        let mut counts = HealthCounts::default();
        assert_eq!(counts.summary(), "Checking…");
        assert_eq!(counts.problems(), None);
        counts.duplicates = Some(12);
        counts.missing = Some(3);
        counts.suspect = Some(5);
        assert_eq!(counts.summary(), "12 duplicates · 3 missing · 5 suspect");
        assert_eq!(counts.problems(), Some(20));
        counts.duplicates = Some(1);
        counts.missing = Some(0);
        assert_eq!(counts.summary(), "1 duplicate · 5 suspect");
        counts.duplicates = Some(0);
        counts.suspect = Some(0);
        assert_eq!(counts.summary(), "All clear");
    }
}
