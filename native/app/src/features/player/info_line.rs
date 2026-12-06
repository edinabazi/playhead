//! The format line left of the transport: `MP3 · 320 kbps · 128 BPM`. When it's wider than the
//! room it has, whole parts drop out, least useful first (`InfoKind::drop_order`), so it never
//! ends halfway through a word. Clicking it opens the signal path, which has everything.

use gpui_kit::{canvas, div, font, point, px, Div, ParentElement, SharedString, Styled, TextAlign, TextRun};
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

/// The line, as wide as its parent, in ink while `lit` and the pointer is over it.
pub fn info_line(parts: Vec<InfoPart>, lit: bool) -> Div {
    let style = TextStyle::Caption;
    div().w_full().h(px(style.line_height())).overflow_hidden().child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let size = px(style.size());
                let hovered = lit && bounds.contains(&window.mouse_position());
                let run = |text: &str| {
                    let mut face = font(theme::sans_family());
                    face.weight = style.weight();
                    TextRun {
                        len: text.len(),
                        font: face,
                        color: if hovered { theme::ink() } else { theme::muted() },
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    }
                };
                let shape = |text: &str, window: &mut gpui_kit::Window| {
                    let text = SharedString::from(text.to_string());
                    window.text_system().shape_line(text.clone(), size, &[run(&text)], None)
                };
                let line = fitted(&parts, |text| shape(text, window).width <= bounds.size.width);
                let shaped = shape(&line, window);
                let top = bounds.origin.y + (bounds.size.height - px(style.line_height())) / 2.0;
                let _ = shaped.paint(
                    point(bounds.origin.x, top),
                    px(style.line_height()),
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            },
        )
        .size_full(),
    )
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
