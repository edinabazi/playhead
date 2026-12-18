//! Settings › Library health's windows, and counting again once one closes.

use gpui_kit::{Context, DismissEvent, Entity, EventEmitter, Window};

use super::PlayheadApp;
use crate::features::settings::CareTool;

impl PlayheadApp {
    /// Opens a care window over Settings.
    pub(super) fn open_care_tool(
        &mut self,
        tool: CareTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match tool {
            CareTool::Duplicates => self.open_duplicates(window, cx),
            CareTool::MissingFiles => self.open_missing_files(window, cx),
            CareTool::LosslessCheck => self.open_lossless_check(window, cx),
        }
    }

    /// Counts the library's health again when `dialog` closes: what it fixed or checked
    /// changes the counts.
    pub(super) fn recount_health_after<V: EventEmitter<DismissEvent>>(
        &mut self,
        dialog: &Entity<V>,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe(dialog, |this, _, _: &DismissEvent, cx| {
            if let Ok(views) = &this.views {
                views.health.update(cx, |health, cx| health.refresh(cx));
            }
        })
        .detach();
    }
}
