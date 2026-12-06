//! The Windows caption buttons, in Windows 11's metrics (46 × 32, flush with the top-right
//! corner) and its own icon font. Each is a native caption area, so Windows itself runs them:
//! hovering maximise opens Snap Layouts, and close sends `WM_CLOSE`, which hides the window into
//! the tray like Alt+F4. The app only paints them.

use std::cell::OnceCell;

use gpui_kit::{
    div, px, rgb, AnyElement, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, WindowControlArea,
};

use super::CAPTION_HEIGHT;
use crate::theme;

const BUTTON_WIDTH: f32 = 46.0;
const GLYPH_SIZE: f32 = 10.0;
/// Windows 11's close-button red, behind a white glyph.
const CLOSE_RED: u32 = 0xC42B1C;

const MINIMIZE: &str = "\u{E921}";
const MAXIMIZE: &str = "\u{E922}";
const RESTORE: &str = "\u{E923}";
const CLOSE: &str = "\u{E8BB}";

thread_local! {
    static ICON_FONT: OnceCell<&'static str> = const { OnceCell::new() };
}

pub fn client_decorations(content: AnyElement, captions: bool, window: &mut Window) -> AnyElement {
    if !captions {
        return content;
    }
    div()
        .relative()
        .size_full()
        .child(content)
        .child(caption_buttons(window))
        .into_any_element()
}

fn caption_buttons(window: &mut Window) -> impl IntoElement {
    let font = icon_font(window);
    let maximized = window.is_maximized();
    div()
        .absolute()
        .top_0()
        .right_0()
        .flex()
        .child(button(
            "caption-minimize",
            WindowControlArea::Min,
            MINIMIZE,
            font,
            false,
        ))
        .child(button(
            "caption-maximize",
            WindowControlArea::Max,
            if maximized { RESTORE } else { MAXIMIZE },
            font,
            false,
        ))
        .child(button(
            "caption-close",
            WindowControlArea::Close,
            CLOSE,
            font,
            true,
        ))
}

fn button(
    id: &'static str,
    area: WindowControlArea,
    glyph: &'static str,
    font: &'static str,
    close: bool,
) -> impl IntoElement {
    div()
        .id(id)
        .group(id)
        // Keeps the strip behind from answering as a title bar (HTCAPTION) over the button.
        .occlude()
        .window_control_area(area)
        .w(px(BUTTON_WIDTH))
        .h(px(CAPTION_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .font_family(font)
        .text_size(px(GLYPH_SIZE))
        .text_color(theme::ink())
        .hover(move |style| {
            if close {
                style.bg(rgb(CLOSE_RED)).text_color(gpui_kit::white())
            } else {
                style.bg(theme::alpha(theme::ink(), 0.06))
            }
        })
        .active(move |style| {
            if close {
                style.bg(theme::alpha(rgb(CLOSE_RED).into(), 0.9))
            } else {
                style.bg(theme::alpha(theme::ink(), 0.04))
            }
        })
        .child(glyph)
}

/// Segoe Fluent Icons (Windows 11), or Segoe MDL2 Assets on Windows 10: the same code points.
fn icon_font(window: &Window) -> &'static str {
    ICON_FONT.with(|font| {
        *font.get_or_init(|| {
            let fluent = window
                .text_system()
                .all_font_names()
                .iter()
                .any(|name| name == "Segoe Fluent Icons");
            if fluent {
                "Segoe Fluent Icons"
            } else {
                "Segoe MDL2 Assets"
            }
        })
    })
}
