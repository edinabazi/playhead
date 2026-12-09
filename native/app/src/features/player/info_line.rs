//! The format line left of the transport: `MP3 · 320 kbps · 128 BPM`. When it's wider than the
//! room it has, whole parts drop out, least useful first (`InfoKind::drop_order`), so it never
//! ends halfway through a word. Clicking it opens the signal path, which has everything.

use gpui_kit::{font, px, Pixels, SharedString, TextRun, Window};
use playhead_model::format::{join_info, InfoPart};

use crate::theme::{self, TextStyle};

/// The parts that fit in `fits`, in their order: the part with the highest drop order goes
/// first, the later one on a tie. The first part always stays.
fn fitted(parts: &[InfoPart], mut fits: impl FnMut(&str) -> bool) -> String {
    let mut kept: Vec<InfoPart> = parts.to_vec();
    loop {
        let line = join_info(&kept);
        if kept.len() <= 1 || fits(&line) {
            return line;
        }
        // `max_by_key` keeps the last of equals, so a tie drops the later part.
        let drop = (1..kept.len())
            .max_by_key(|&index| kept[index].kind.drop_order())
            .unwrap_or(kept.len() - 1);
        kept.remove(drop);
    }
}

/// Joins `parts`, dropping lower-priority parts until the shaped text fits inside `max_width`.
/// When `max_width` hasn't been measured yet (`<= 0`), returns the full line.
pub fn fit(parts: &[InfoPart], max_width: Pixels, window: &Window) -> String {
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
    fitted(parts, |text| {
        let run = TextRun {
            len: text.len(),
            font: face.clone(),
            color: theme::muted(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped =
            window
                .text_system()
                .shape_line(SharedString::from(text.to_string()), size, &[run], None);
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
        .map(|(kind, text)| InfoPart { kind, text: text.into() })
        .to_vec()
    }

    #[test]
    fn a_line_that_fits_stays_whole() {
        assert_eq!(fitted(&parts(), |_| true), "MP3 · 48 kHz · 320 kbps · 128 BPM");
    }

    #[test]
    fn the_bit_rate_goes_first_then_the_tempo() {
        assert_eq!(fitted(&parts(), |line| line.len() <= 24), "MP3 · 48 kHz · 128 BPM");
        assert_eq!(fitted(&parts(), |line| line.len() <= 14), "MP3 · 48 kHz");
    }

    #[test]
    fn the_format_always_stays() {
        assert_eq!(fitted(&parts(), |_| false), "MP3");
    }
}
