//! One line of text with letter spacing. GPUI's text has no tracking, so this shapes the line
//! itself and draws each glyph moved along by the tracking for every character before it. The
//! font's own kerning stays, since the positions come from the shaped line. For display type
//! only: one line, no wrapping, no selection, and it fills its parent's width, the line set
//! left or centred in it.

use gpui_kit::{
    canvas, div, font, point, px, Div, FontWeight, Hsla, ParentElement, SharedString, Styled,
    TextRun,
};

#[derive(Clone)]
pub struct Line {
    pub family: SharedString,
    pub size: f32,
    pub line_height: f32,
    pub weight: FontWeight,
    pub color: Hsla,
    /// Letter spacing in em: negative tightens.
    pub tracking_em: f32,
    /// Centred in the width rather than set from its left edge.
    pub centred: bool,
}

/// `text` drawn as `line` says, `line.line_height` tall and as wide as its parent.
pub fn tracked(text: impl Into<SharedString>, line: Line) -> Div {
    let text: SharedString = text.into();
    let height = line.line_height;
    div().w_full().h(px(height)).child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let mut face = font(line.family.clone());
                face.weight = line.weight;
                let run = TextRun {
                    len: text.len(),
                    font: face,
                    color: line.color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let size = px(line.size);
                let shaped = window.text_system().shape_line(text.clone(), size, &[run], None);
                let step = line.size * line.tracking_em;
                let glyphs: usize = shaped.runs.iter().map(|run| run.glyphs.len()).sum();
                let width = shaped.width + px(step * glyphs.saturating_sub(1) as f32);
                let left = if line.centred {
                    bounds.origin.x + (bounds.size.width - width) / 2.0
                } else {
                    bounds.origin.x
                };
                let top = (px(height) - shaped.ascent - shaped.descent) / 2.0 + shaped.ascent;
                let mut index = 0;
                for run in &shaped.runs {
                    for glyph in &run.glyphs {
                        let origin = point(
                            left + glyph.position.x + px(step * index as f32),
                            bounds.origin.y + top + glyph.position.y,
                        );
                        let _ = window.paint_glyph(origin, run.font_id, glyph.id, size, line.color);
                        index += 1;
                    }
                }
            },
        )
        .size_full(),
    )
}
