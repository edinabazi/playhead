//! The DJ pane's settings: the performance keys, how keys and tempos read, and where
//! rekordbox exports go.

use serde::{Deserialize, Serialize};

use crate::harmonic::CamelotKey;
use crate::records::Extra;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyNotation {
    /// "8A · Am", as analysis has always written it.
    #[default]
    Both,
    Camelot,
    OpenKey,
    Musical,
}

impl KeyNotation {
    pub const ALL: [Self; 4] = [Self::Both, Self::Camelot, Self::OpenKey, Self::Musical];

    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "Both",
            Self::Camelot => "Camelot",
            Self::OpenKey => "Open Key",
            Self::Musical => "Musical",
        }
    }

    /// A key as this notation writes it; one it can't read stays as it is.
    pub fn format(self, raw: &str) -> String {
        let Some(key) = CamelotKey::parse(raw) else {
            return raw.to_string();
        };
        match self {
            Self::Both => format!("{} · {}", key.code(), key.musical()),
            Self::Camelot => key.code(),
            Self::OpenKey => key.open_key(),
            Self::Musical => key.musical().to_string(),
        }
    }
}

/// The range tempos are shown in: a 174 BPM track reads as 87 in 70–140.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BpmRange {
    #[default]
    AsDetected,
    Low,
    High,
}

impl BpmRange {
    pub const ALL: [Self; 3] = [Self::AsDetected, Self::Low, Self::High];

    pub fn label(self) -> &'static str {
        match self {
            Self::AsDetected => "As read",
            Self::Low => "70–140",
            Self::High => "85–170",
        }
    }

    fn bounds(self) -> Option<(f64, f64)> {
        match self {
            Self::AsDetected => None,
            Self::Low => Some((70.0, 140.0)),
            Self::High => Some((85.0, 170.0)),
        }
    }

    /// `bpm` halved or doubled into the range.
    pub fn fold(self, bpm: f64) -> f64 {
        let Some((low, high)) = self.bounds() else {
            return bpm;
        };
        if bpm <= 0.0 {
            return bpm;
        }
        let mut folded = bpm;
        while folded > high {
            folded /= 2.0;
        }
        while folded < low {
            folded *= 2.0;
        }
        folded
    }
}

pub const LOOP_LENGTHS: [(&str, f64); 4] = [("1", 1.0), ("2", 2.0), ("4", 4.0), ("8", 8.0)];
pub const JUMP_SIZES: [(&str, f64); 4] = [("4", 4.0), ("8", 8.0), ("16", 16.0), ("32", 32.0)];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DjSettings {
    /// Hot cues, loops and bar jumps on the keyboard.
    pub tools: bool,
    pub key_notation: KeyNotation,
    pub bpm_range: BpmRange,
    #[serde(skip_serializing_if = "super::look::is_default")]
    pub keep_bitrate_and_bpm: bool,
    /// The length `O` loops, in bars.
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub loop_bars: f64,
    /// How far `[` and `]` jump, in bars; with Option, twice as far.
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub jump_bars: f64,
    /// Where rekordbox exports are offered first; the Documents folder when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_folder: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for DjSettings {
    fn default() -> Self {
        Self {
            tools: true,
            key_notation: KeyNotation::Both,
            bpm_range: BpmRange::AsDetected,
            keep_bitrate_and_bpm: false,
            loop_bars: 4.0,
            jump_bars: 8.0,
            export_folder: None,
            extra: Extra::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_key_in_each_notation() {
        assert_eq!(KeyNotation::Both.format("8A · Am"), "8A · Am");
        assert_eq!(KeyNotation::Camelot.format("8A · Am"), "8A");
        assert_eq!(KeyNotation::OpenKey.format("8A · Am"), "1m");
        assert_eq!(KeyNotation::Musical.format("8B"), "C");
        assert_eq!(KeyNotation::OpenKey.format("1A"), "6m");
        assert_eq!(KeyNotation::Musical.format("Abm"), "Abm");
        assert_eq!(KeyNotation::Camelot.format("weird"), "weird");
    }

    #[test]
    fn folds_tempos_into_the_range() {
        assert_eq!(BpmRange::AsDetected.fold(174.0), 174.0);
        assert_eq!(BpmRange::Low.fold(174.0), 87.0);
        assert_eq!(BpmRange::Low.fold(128.0), 128.0);
        assert_eq!(BpmRange::High.fold(80.0), 160.0);
        assert_eq!(BpmRange::High.fold(174.0), 87.0);
        assert_eq!(BpmRange::High.fold(0.0), 0.0);
    }
}
