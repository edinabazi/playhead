//! Hot cues in rekordbox XML: each `TRACK` in the collection holds `POSITION_MARK`s, where
//! `Num` 0–7 is hot cue A–H (Playhead's 1–8) and `-1` a memory cue. Colours are plain RGB, so
//! they're read as the nearest of Playhead's eight and written as rekordbox's own palette.

use super::leading_number;
use super::xml::{attribute, attributes, escape, tags};
use crate::actions::{marker_slot_map, MAX_HOT_CUES};
use crate::records::{MarkerColor, TrackMarker};

/// A hot cue a playlist file carries for one track.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportCue {
    /// `1..=8`.
    pub slot: u8,
    pub time: f64,
    pub label: Option<String>,
    pub color: Option<MarkerColor>,
}

/// rekordbox's hot cue colours, one per Playhead colour.
fn rgb(color: MarkerColor) -> (u8, u8, u8) {
    match color {
        MarkerColor::Yellow => (195, 175, 4),
        MarkerColor::Orange => (224, 100, 27),
        MarkerColor::Red => (230, 40, 40),
        MarkerColor::Pink => (222, 68, 207),
        MarkerColor::Purple => (170, 114, 255),
        MarkerColor::Blue => (48, 90, 255),
        MarkerColor::Cyan => (80, 180, 255),
        MarkerColor::Green => (40, 226, 20),
    }
}

fn nearest(red: f64, green: f64, blue: f64) -> MarkerColor {
    let distance = |color: &MarkerColor| {
        let (r, g, b) = rgb(*color);
        (f64::from(r) - red).powi(2)
            + (f64::from(g) - green).powi(2)
            + (f64::from(b) - blue).powi(2)
    };
    MarkerColor::ALL
        .into_iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or_default()
}

/// The hot cues in one collection `TRACK`'s body. Memory cues are left out: Playhead would
/// otherwise hand them free hot cue slots.
pub(super) fn read_position_marks(body: &str) -> Vec<ImportCue> {
    let mut cues: Vec<ImportCue> = Vec::new();
    for raw in tags(body, "POSITION_MARK") {
        let attrs = attributes(raw);
        let number = |name| attribute(&attrs, name).and_then(leading_number);
        let Some(num) = number("Num").filter(|num| *num >= 0.0) else {
            continue;
        };
        let slot = num as u8 + 1;
        let Some(time) = number("Start").filter(|time| *time >= 0.0) else {
            continue;
        };
        if slot > MAX_HOT_CUES || cues.iter().any(|cue| cue.slot == slot) {
            continue;
        }
        let color = match (number("Red"), number("Green"), number("Blue")) {
            (Some(r), Some(g), Some(b)) => Some(nearest(r, g, b)),
            _ => None,
        };
        cues.push(ImportCue {
            slot,
            time,
            label: attribute(&attrs, "Name").map(String::from),
            color,
        });
    }
    cues
}

/// `POSITION_MARK` lines for a track's markers: hot cues 1–8 as `Num` 0–7, and any marker
/// without a slot as a memory cue.
pub(super) fn position_marks(markers: &[TrackMarker], indent: &str) -> Vec<String> {
    marker_slot_map(markers)
        .into_iter()
        .zip(markers)
        .map(|(slot, marker)| {
            let num = slot.map_or(-1, |slot| i32::from(slot) - 1);
            let mut line = format!(
                "{indent}<POSITION_MARK Name=\"{}\" Type=\"0\" Start=\"{:.3}\" Num=\"{num}\"",
                escape(&marker.label),
                marker.time.max(0.0)
            );
            if slot.is_some() {
                let (r, g, b) = rgb(marker.color.unwrap_or_default());
                line.push_str(&format!(" Red=\"{r}\" Green=\"{g}\" Blue=\"{b}\""));
            }
            line.push_str(" />");
            line
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(time: f64, label: &str, slot: Option<u8>, color: Option<MarkerColor>) -> TrackMarker {
        TrackMarker {
            id: label.into(),
            time,
            label: label.into(),
            color,
            slot,
            extra: Default::default(),
        }
    }

    #[test]
    fn hot_cues_round_trip_with_names_and_colours() {
        let markers = [
            marker(1.5, "Intro", Some(1), Some(MarkerColor::Blue)),
            marker(64.25, "Drop & build", Some(3), Some(MarkerColor::Red)),
            marker(90.0, "Memory", None, None),
        ];
        // An unslotted marker takes the lowest free slot (2), so it goes out as a hot cue too.
        let lines = position_marks(&markers, "");
        assert_eq!(
            lines[1],
            r#"<POSITION_MARK Name="Drop &amp; build" Type="0" Start="64.250" Num="2" Red="230" Green="40" Blue="40" />"#
        );
        let cues = read_position_marks(&lines.join("\n"));
        assert_eq!(cues.len(), 3);
        assert_eq!(
            cues[1],
            ImportCue {
                slot: 3,
                time: 64.25,
                label: Some("Drop & build".into()),
                color: Some(MarkerColor::Red),
            }
        );
    }

    #[test]
    fn memory_cues_and_odd_marks_are_skipped() {
        let body = r#"
            <POSITION_MARK Name="" Type="0" Start="10.0" Num="-1" />
            <POSITION_MARK Name="" Type="0" Start="12.0" Num="0" Red="16" Green="177" Blue="118" />
            <POSITION_MARK Name="" Type="0" Start="20.0" Num="0" />
            <POSITION_MARK Name="" Type="0" Start="30.0" Num="9" />
        "#;
        let cues = read_position_marks(body);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].slot, 1);
        assert_eq!(cues[0].label, None);
        assert_eq!(cues[0].color, Some(MarkerColor::Green));
    }
}
