//! The app's own icon, the one in the Dock and the About panel, drawn in a view.

use std::sync::{Arc, LazyLock};

use gpui_kit::{div, img, px, Div, Image, ImageFormat, ParentElement, Styled};

const PNG: &[u8] = include_bytes!("../../../../resources/playhead-icon.png");
/// The icon's shape fills this share of its 1024 px canvas (95 px to 929 px); the rest is the
/// transparent margin macOS icons keep around the shape.
const SHAPE: f32 = 834.0 / 1024.0;

/// Decoded once: every frame of an animation would otherwise hash the whole file again.
static ICON: LazyLock<Arc<Image>> = LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, PNG.to_vec())));

/// The icon with its shape `size` wide. The box is the shape's, so it lines up with text beside
/// or under it; the canvas's empty margin hangs outside the box.
pub fn app_icon(size: f32) -> Div {
    let canvas = size / SHAPE;
    let margin = (canvas - size) / 2.0;
    div().relative().flex_none().size(px(size)).child(
        img(ICON.clone())
            .absolute()
            .left(px(-margin))
            .top(px(-margin))
            .size(px(canvas)),
    )
}
