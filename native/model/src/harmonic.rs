//! Harmonic (Camelot wheel) and BPM matching for DJ track selection.
//!
//! Parses Camelot codes (`8A`, `11B`), Open Key codes (`1m`, `4d`), and standard musical key
//! names (`Am`, `F#m`, `Bb`, `C major`, `Eb minor`), then checks whether a candidate track sits
//! harmonically close (same key, ±1 on the wheel, or relative major/minor) and within a BPM
//! pitch window (default ±6%, including half-time and double-time).

/// Standard DJ pitch tolerance for BPM matching (±6%, matching the tightest CDJ range).
pub const DEFAULT_BPM_TOLERANCE_PERCENT: f64 = 6.0;

/// How the track list applies harmonic / BPM matching to the currently playing track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HarmonicMatchMode {
    #[default]
    Off,
    /// Highlight compatible tracks in place (dimming incompatible ones slightly).
    Highlight,
    /// Filter the track list down to compatible tracks only.
    Filter,
}

impl HarmonicMatchMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Highlight,
            Self::Highlight => Self::Filter,
            Self::Filter => Self::Off,
        }
    }
}

/// A position on the 24-slot Camelot wheel (`1A`..=`12A` minor, `1B`..=`12B` major).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CamelotKey {
    /// `1..=12`.
    pub number: u8,
    /// `true` for major (`B`), `false` for minor (`A`).
    pub major: bool,
}

impl CamelotKey {
    pub fn new(number: u8, major: bool) -> Option<Self> {
        (1..=12).contains(&number).then_some(Self { number, major })
    }

    pub fn code(self) -> String {
        format!("{}{}", self.number, if self.major { 'B' } else { 'A' })
    }

    /// The Open Key name: Camelot 8A is 1m, 8B is 1d.
    pub fn open_key(self) -> String {
        let number = (self.number + 4) % 12 + 1;
        format!("{number}{}", if self.major { 'd' } else { 'm' })
    }

    /// The musical name: 8A is Am, 8B is C.
    pub fn musical(self) -> &'static str {
        const MAJOR: [&str; 12] = [
            "B", "F#", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E",
        ];
        const MINOR: [&str; 12] = [
            "Abm", "Ebm", "Bbm", "Fm", "Cm", "Gm", "Dm", "Am", "Em", "Bm", "F#m", "C#m",
        ];
        let index = usize::from(self.number - 1);
        if self.major {
            MAJOR[index]
        } else {
            MINOR[index]
        }
    }

    /// Parses Camelot (`8A`, `08A`, `12B`), Open Key (`1m`, `4d`), or standard musical key strings
    /// (`Am`, `F#m`, `Gb`, `C major`, `8A · Am`, `Am (8A)`).
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        // Check token-by-token first so strings like "8A · Am" or "Am (8A)" resolve cleanly.
        for token in trimmed.split(|c: char| {
            c.is_whitespace() || matches!(c, '·' | '|' | '/' | '(' | ')' | '[' | ']' | ',')
        }) {
            if let Some(key) = parse_camelot_token(token) {
                return Some(key);
            }
        }
        if let Some(key) = parse_open_key(trimmed) {
            return Some(key);
        }
        parse_musical_key(trimmed)
    }

    /// The four harmonically compatible positions on the Camelot wheel:
    /// exact match, -1 step, +1 step, and relative major/minor.
    pub fn compatible(self) -> [Self; 4] {
        let prev = if self.number == 1 { 12 } else { self.number - 1 };
        let next = if self.number == 12 { 1 } else { self.number + 1 };
        [
            self,
            Self {
                number: prev,
                major: self.major,
            },
            Self {
                number: next,
                major: self.major,
            },
            Self {
                number: self.number,
                major: !self.major,
            },
        ]
    }

    pub fn is_compatible_with(self, other: Self) -> bool {
        self.compatible().contains(&other)
    }

    /// Uppercase canonical string aliases stored in `track_keys.key_label` for SQL filtering.
    pub fn sql_aliases(self) -> Vec<String> {
        let letter = if self.major { 'B' } else { 'A' };
        let mut out = vec![format!("{}{letter}", self.number)];
        if self.number < 10 {
            out.push(format!("0{}{letter}", self.number));
        }
        // Open Key mapping: Camelot 8A = 1m, 8B = 1d (offset by -7 mod 12).
        let open_num = ((self.number + 4) % 12) + 1;
        let open_letter = if self.major { 'D' } else { 'M' };
        out.push(format!("{open_num}{open_letter}"));
        if open_num < 10 {
            out.push(format!("0{open_num}{open_letter}"));
        }
        for &name in musical_aliases(self) {
            out.push(name.to_string());
        }
        out
    }
}

/// Reference target derived from the currently playing track (using effective BPM with pitch).
#[derive(Clone, Debug, PartialEq)]
pub struct HarmonicTarget {
    pub track_id: String,
    pub bpm: Option<f64>,
    pub key: Option<CamelotKey>,
    pub tolerance_percent: f64,
}

/// How well a candidate track matches the playing track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchStrength {
    /// Matches both key and BPM (or whichever single attribute the playing track has).
    Full,
    /// Only one of key/BPM matched when the playing track has both (used for subtle highlights).
    Partial,
    None,
}

impl HarmonicTarget {
    pub fn new(
        track_id: String,
        effective_bpm: Option<f64>,
        musical_key: Option<&str>,
    ) -> Option<Self> {
        let bpm = effective_bpm.filter(|b| b.is_finite() && *b > 0.0);
        let key = musical_key.and_then(CamelotKey::parse);
        if bpm.is_none() && key.is_none() {
            return None;
        }
        Some(Self {
            track_id,
            bpm,
            key,
            tolerance_percent: DEFAULT_BPM_TOLERANCE_PERCENT,
        })
    }

    /// Short human-readable summary for tooltips and header badges (e.g. `"8A · 128 BPM"`).
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(key) = self.key {
            parts.push(key.code());
        }
        if let Some(bpm) = self.bpm {
            parts.push(format!("{} BPM", bpm.round() as u32));
        }
        parts.join(" · ")
    }

    /// Compatible key aliases for SQLite `IN (...)` filtering, when the target has a key.
    pub fn compatible_sql_keys(&self) -> Option<Vec<String>> {
        let key = self.key?;
        let mut aliases = Vec::new();
        for compat in key.compatible() {
            aliases.extend(compat.sql_aliases());
        }
        Some(aliases)
    }

    /// Compatible BPM `(min, max)` intervals (1x, half-time 0.5x, double-time 2x) for SQLite filtering.
    pub fn compatible_bpm_ranges(&self) -> Option<Vec<(f64, f64)>> {
        let bpm = self.bpm?;
        let frac = self.tolerance_percent / 100.0;
        let lo = 1.0 - frac;
        let hi = 1.0 + frac;
        Some(vec![
            (bpm * lo, bpm * hi),
            (bpm * 0.5 * lo, bpm * 0.5 * hi),
            (bpm * 2.0 * lo, bpm * 2.0 * hi),
        ])
    }

    pub fn key_matches(&self, candidate_key: Option<&str>) -> bool {
        match (self.key, candidate_key.and_then(CamelotKey::parse)) {
            (Some(target), Some(cand)) => target.is_compatible_with(cand),
            _ => false,
        }
    }

    pub fn bpm_matches(&self, candidate_bpm: Option<f64>) -> bool {
        match (self.bpm, candidate_bpm.filter(|b| b.is_finite() && *b > 0.0)) {
            (Some(target), Some(cand)) => bpm_within_tolerance(target, cand, self.tolerance_percent),
            _ => false,
        }
    }

    /// Evaluates whether `candidate` matches the playing track.
    pub fn evaluate(&self, candidate_bpm: Option<f64>, candidate_key: Option<&str>) -> MatchStrength {
        match (self.bpm.is_some(), self.key.is_some()) {
            (true, true) => match (
                self.bpm_matches(candidate_bpm),
                self.key_matches(candidate_key),
            ) {
                (true, true) => MatchStrength::Full,
                (true, false) | (false, true) => MatchStrength::Partial,
                (false, false) => MatchStrength::None,
            },
            (true, false) => {
                if self.bpm_matches(candidate_bpm) {
                    MatchStrength::Full
                } else {
                    MatchStrength::None
                }
            }
            (false, true) => {
                if self.key_matches(candidate_key) {
                    MatchStrength::Full
                } else {
                    MatchStrength::None
                }
            }
            (false, false) => MatchStrength::None,
        }
    }

    /// True if the track passes Filter mode (full match, or is the currently playing track itself).
    pub fn passes_filter(
        &self,
        track_id: &str,
        candidate_bpm: Option<f64>,
        candidate_key: Option<&str>,
    ) -> bool {
        track_id == self.track_id || self.evaluate(candidate_bpm, candidate_key) == MatchStrength::Full
    }
}

/// Checks if `candidate_bpm` is within `±tolerance_percent` of `reference_bpm`,
/// including clean half-time (`0.5×`) and double-time (`2×`) mixes.
pub fn bpm_within_tolerance(reference_bpm: f64, candidate_bpm: f64, tolerance_percent: f64) -> bool {
    if !reference_bpm.is_finite()
        || !candidate_bpm.is_finite()
        || reference_bpm <= 0.0
        || candidate_bpm <= 0.0
    {
        return false;
    }
    let frac = tolerance_percent.max(0.0) / 100.0;
    [1.0, 0.5, 2.0].into_iter().any(|scale| {
        let target = reference_bpm * scale;
        ((candidate_bpm - target).abs() / target) <= frac + 1e-9
    })
}

fn parse_camelot_token(token: &str) -> Option<CamelotKey> {
    let bytes = token.as_bytes();
    if bytes.len() < 2 || bytes.len() > 3 {
        return None;
    }
    let last = bytes[bytes.len() - 1].to_ascii_uppercase();
    let major = match last {
        b'A' => false,
        b'B' => true,
        _ => return None,
    };
    let num: u8 = std::str::from_utf8(&bytes[..bytes.len() - 1]).ok()?.parse().ok()?;
    CamelotKey::new(num, major)
}

fn parse_open_key(raw: &str) -> Option<CamelotKey> {
    let bytes = raw.trim().as_bytes();
    if bytes.len() < 2 || bytes.len() > 3 {
        return None;
    }
    let last = bytes[bytes.len() - 1].to_ascii_lowercase();
    let major = match last {
        b'm' => false,
        b'd' => true,
        _ => return None,
    };
    let open_num: u8 = std::str::from_utf8(&bytes[..bytes.len() - 1]).ok()?.parse().ok()?;
    if !(1..=12).contains(&open_num) {
        return None;
    }
    // Open Key 1m -> Camelot 8A, 1d -> 8B (offset +7 mod 12).
    let camelot_num = ((open_num + 6) % 12) + 1;
    CamelotKey::new(camelot_num, major)
}

fn parse_musical_key(raw: &str) -> Option<CamelotKey> {
    let normalized = raw
        .trim()
        .replace('♯', "#")
        .replace('♭', "b")
        .to_ascii_lowercase();
    let mut chars = normalized.chars().peekable();
    let base: i32 = match chars.next()? {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        'b' => 11,
        _ => return None,
    };
    let accidental = match chars.peek().copied() {
        Some('#') => {
            chars.next();
            1
        }
        Some('b') => {
            chars.next();
            -1
        }
        _ => 0,
    };
    let pitch_class = (base + accidental).rem_euclid(12) as usize;
    let rest: String = chars.collect();
    let rest = rest.trim();
    let major = match rest {
        "" | "maj" | "major" => true,
        "m" | "min" | "minor" => false,
        _ => return None,
    };
    // Pitch class (C=0..B=11) -> Camelot number.
    const MAJOR_CAMELOT: [u8; 12] = [8, 3, 10, 5, 12, 7, 2, 9, 4, 11, 6, 1];
    const MINOR_CAMELOT: [u8; 12] = [5, 12, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10];
    let number = if major {
        MAJOR_CAMELOT[pitch_class]
    } else {
        MINOR_CAMELOT[pitch_class]
    };
    CamelotKey::new(number, major)
}

fn musical_aliases(key: CamelotKey) -> &'static [&'static str] {
    match (key.number, key.major) {
        (1, false) => &["ABM", "G#M", "AB MINOR", "G# MINOR", "AB MIN", "G# MIN"],
        (2, false) => &["EBM", "D#M", "EB MINOR", "D# MINOR", "EB MIN", "D# MIN"],
        (3, false) => &["BBM", "A#M", "BB MINOR", "A# MINOR", "BB MIN", "A# MIN"],
        (4, false) => &["FM", "F MINOR", "F MIN"],
        (5, false) => &["CM", "C MINOR", "C MIN"],
        (6, false) => &["GM", "G MINOR", "G MIN"],
        (7, false) => &["DM", "D MINOR", "D MIN"],
        (8, false) => &["AM", "A MINOR", "A MIN"],
        (9, false) => &["EM", "E MINOR", "E MIN"],
        (10, false) => &["BM", "B MINOR", "B MIN"],
        (11, false) => &["F#M", "GBM", "F# MINOR", "GB MINOR", "F# MIN", "GB MIN"],
        (12, false) => &["C#M", "DBM", "C# MINOR", "DB MINOR", "C# MIN", "DB MIN"],
        (1, true) => &["B", "B MAJOR", "B MAJ"],
        (2, true) => &["F#", "GB", "F# MAJOR", "GB MAJOR", "F# MAJ", "GB MAJ"],
        (3, true) => &["DB", "C#", "DB MAJOR", "C# MAJOR", "DB MAJ", "C# MAJ"],
        (4, true) => &["AB", "G#", "AB MAJOR", "G# MAJOR", "AB MAJ", "G# MAJ"],
        (5, true) => &["EB", "D#", "EB MAJOR", "D# MAJOR", "EB MAJ", "D# MAJ"],
        (6, true) => &["BB", "A#", "BB MAJOR", "A# MAJOR", "BB MAJ", "A# MAJ"],
        (7, true) => &["F", "F MAJOR", "F MAJ"],
        (8, true) => &["C", "C MAJOR", "C MAJ"],
        (9, true) => &["G", "G MAJOR", "G MAJ"],
        (10, true) => &["D", "D MAJOR", "D MAJ"],
        (11, true) => &["A", "A MAJOR", "A MAJ"],
        (12, true) => &["E", "E MAJOR", "E MAJ"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_camelot_open_key_and_standard_key_names() {
        assert_eq!(CamelotKey::parse("8A"), CamelotKey::new(8, false));
        assert_eq!(CamelotKey::parse("08a"), CamelotKey::new(8, false));
        assert_eq!(CamelotKey::parse("12B"), CamelotKey::new(12, true));
        assert_eq!(CamelotKey::parse("Am"), CamelotKey::new(8, false));
        assert_eq!(CamelotKey::parse("C major"), CamelotKey::new(8, true));
        assert_eq!(CamelotKey::parse("F#m"), CamelotKey::new(11, false));
        assert_eq!(CamelotKey::parse("Gb minor"), CamelotKey::new(11, false));
        assert_eq!(CamelotKey::parse("1m"), CamelotKey::new(8, false));
        assert_eq!(CamelotKey::parse("1d"), CamelotKey::new(8, true));
        assert_eq!(CamelotKey::parse("8A · Am"), CamelotKey::new(8, false));
        assert_eq!(CamelotKey::parse(""), None);
    }

    #[test]
    fn camelot_wheel_wraps_around_twelve_and_one() {
        let twelve_a = CamelotKey::new(12, false).unwrap();
        let compat = twelve_a.compatible();
        assert!(compat.contains(&CamelotKey::new(12, false).unwrap()));
        assert!(compat.contains(&CamelotKey::new(11, false).unwrap()));
        assert!(compat.contains(&CamelotKey::new(1, false).unwrap()));
        assert!(compat.contains(&CamelotKey::new(12, true).unwrap()));
        assert!(!twelve_a.is_compatible_with(CamelotKey::new(11, true).unwrap()));
        assert!(!twelve_a.is_compatible_with(CamelotKey::new(2, false).unwrap()));
    }

    #[test]
    fn bpm_matching_covers_six_percent_and_half_double_time() {
        // 128 BPM ±6% = [120.32, 135.68]
        assert!(bpm_within_tolerance(128.0, 128.0, 6.0));
        assert!(bpm_within_tolerance(128.0, 121.0, 6.0));
        assert!(bpm_within_tolerance(128.0, 135.5, 6.0));
        assert!(!bpm_within_tolerance(128.0, 118.0, 6.0));
        assert!(!bpm_within_tolerance(128.0, 140.0, 6.0));
        // Half-time & double-time mixes (e.g. 140 BPM UKG/dubstep <-> 70 BPM)
        assert!(bpm_within_tolerance(140.0, 70.0, 6.0));
        assert!(bpm_within_tolerance(140.0, 73.0, 6.0));
        assert!(bpm_within_tolerance(70.0, 142.0, 6.0));
    }

    #[test]
    fn harmonic_target_evaluates_full_partial_and_none() {
        let target = HarmonicTarget::new("playing".into(), Some(126.0), Some("8A")).unwrap();
        assert_eq!(target.summary(), "8A · 126 BPM");
        assert_eq!(target.evaluate(Some(128.0), Some("9A")), MatchStrength::Full);
        assert_eq!(target.evaluate(Some(128.0), Some("8B")), MatchStrength::Full);
        assert_eq!(target.evaluate(Some(128.0), Some("3A")), MatchStrength::Partial);
        assert_eq!(target.evaluate(Some(95.0), Some("7A")), MatchStrength::Partial);
        assert_eq!(target.evaluate(Some(95.0), Some("3B")), MatchStrength::None);
        // Playing track itself always passes filter mode.
        assert!(target.passes_filter("playing", None, None));
    }
}
