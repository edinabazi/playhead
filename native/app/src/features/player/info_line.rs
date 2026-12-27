//! The format line left of the transport: `MP3 · 320 kbps · 128 BPM`. When it's wider than the
//! room it has, whole parts drop out, least useful first (`InfoKind::drop_order`), so it never
//! ends halfway through a word. Clicking it opens the signal path, which has everything.

use gpui_kit::{font, px, Pixels, SharedString, TextRun, Window};
use playhead_model::format::{join_info, InfoKind, InfoPart};

use crate::theme::{self, TextStyle};

/// The parts that fit in `fits`, in their order: the part with the highest drop order goes
/// first, the later one on a tie. In DJ mode drop quality and format before the pinned
/// values, stacking the two if they cannot fit side by side.
fn fitted(parts: &[InfoPart], pin: bool, mut fits: impl FnMut(&str) -> bool) -> String {
    let mut kept: Vec<InfoPart> = parts.to_vec();
    loop {
        let line = join_info(&kept);
        if kept.len() <= 1 || fits(&line) {
            return line;
        }
        if pin
            && kept
                .iter()
                .any(|p| matches!(p.kind, InfoKind::BitRate | InfoKind::Bpm))
        {
            if let Some(index) = kept
                .iter()
                .rposition(|p| matches!(p.kind, InfoKind::Format | InfoKind::Quality))
            {
                kept.remove(index);
                continue;
            }
            return kept
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
        }
        // Equal priorities drop the later part first.
        let drop = (1..kept.len())
            .max_by_key(|&index| kept[index].kind.drop_order())
            .unwrap_or(kept.len() - 1);
        kept.remove(drop);
    }
}

/// Joins `parts`, dropping lower-priority parts until the shaped text fits inside `max_width`.
/// When `max_width` hasn't been measured yet (`<= 0`), returns the full line.
pub fn fit(parts: &[InfoPart], max_width: Pixels, pin: bool, window: &Window) -> String {
    if parts.is_empty() {
        return String::new();
    }
    if max_width <= px(0.0) {
        return join_info(parts);
    }
    let style = TextStyle::Caption;
    let size = px(style.size());
    let mut face = font(theme::sans_family());
    face.weight = style.weight();
    fitted(parts, pin, |text| {
        let run = TextRun {
            len: text.len(),
            font: face.clone(),
            color: theme::muted(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(
            SharedString::from(text.to_string()),
            size,
            &[run],
            None,
        );
        shaped.width <= max_width
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use playhead_model::format::InfoKind;

    fn parts() -> Vec<InfoPart> {
        [
            (InfoKind::Format, "MP3"),
            (InfoKind::Quality, "48 kHz"),
            (InfoKind::BitRate, "320 kbps"),
            (InfoKind::Bpm, "128 BPM"),
        ]
        .map(|(kind, text)| InfoPart {
            kind,
            text: text.into(),
        })
        .to_vec()
    }

    #[test]
    fn a_line_that_fits_stays_whole() {
        assert_eq!(
            fitted(&parts(), false, |_| true),
            "MP3 · 48 kHz · 320 kbps · 128 BPM"
        );
    }

    #[test]
    fn the_bit_rate_goes_first_then_the_tempo() {
        assert_eq!(
            fitted(&parts(), false, |line| line.len() <= 24),
            "MP3 · 48 kHz · 128 BPM"
        );
        assert_eq!(
            fitted(&parts(), false, |line| line.len() <= 14),
            "MP3 · 48 kHz"
        );
    }

    #[test]
    fn dj_display_keeps_both_values_in_a_narrow_player() {
        assert_eq!(
            fitted(&parts(), true, |s| s.len() <= 20),
            "320 kbps · 128 BPM"
        );
        assert_eq!(fitted(&parts(), true, |_| false), "320 kbps\n128 BPM");
    }

    #[test]
    fn the_format_always_stays() {
        assert_eq!(fitted(&parts(), false, |_| false), "MP3");
    }
}
