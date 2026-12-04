//! The root view: the sidebar and the main column side by side, and nothing else.

use gpui_kit::{
    div, linear_color_stop, linear_gradient, prelude::*, px, Context, IntoElement, ParentElement,
    Render, Styled, Task, Window,
};
use playhead_model::paths::DataPaths;

use crate::features::sidebar::SidebarHeader;
use crate::{theme, window as frame};

pub struct PlayheadApp {
    paths: DataPaths,
    app_transparency: f64,
    save_frame: Option<Task<()>>,
}

impl PlayheadApp {
    pub fn new(paths: DataPaths, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_bounds(window, |this, window, cx| {
            let state = frame::frame_of(window.window_bounds());
            this.save_frame = Some(frame::save_later(this.paths.window_state(), state, cx));
        })
        .detach();
        Self {
            paths,
            app_transparency: 95.0,
            save_frame: None,
        }
    }
}

impl Render for PlayheadApp {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let alpha = theme::shell_alpha(self.app_transparency);
        div()
            .id("app-shell")
            .size_full()
            .flex()
            .gap(px(theme::SHELL_GAP))
            .p(px(theme::SHELL_PADDING))
            .font_family(theme::sans_family())
            .text_color(theme::foreground())
            .text_size(px(theme::TEXT_BASE))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(theme::shell_top(alpha), 0.0),
                linear_color_stop(theme::shell_bottom(alpha), 1.0),
            ))
            .child(
                frame::drag_region(div())
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(theme::SIDEBAR_WIDTH))
                    .h_full()
                    .overflow_hidden()
                    .rounded(px(theme::PANEL_RADIUS))
                    .bg(theme::sidebar_background())
                    .pt(px(theme::SIDEBAR_PADDING_TOP))
                    .px(px(theme::SIDEBAR_PADDING_X))
                    .pb(px(theme::SIDEBAR_PADDING_BOTTOM))
                    .child(SidebarHeader::default()),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(theme::MAIN_GAP))
                    .child(
                        frame::drag_region(div())
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(theme::TOP_DRAG_HEIGHT)),
                    ),
            )
    }
}
