//! The Library health page's requests, and counting again once a care dialog closes.

use gpui_kit::{Context, DismissEvent, Entity, EventEmitter, Window};

use super::PlayheadApp;
use crate::features::health::{HealthEvent, HealthPage};

impl PlayheadApp {
    pub(super) fn on_health(
        &mut self,
        _: &Entity<HealthPage>,
        event: &HealthEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            HealthEvent::Duplicates => self.open_duplicates(window, cx),
            HealthEvent::MissingFiles => self.open_missing_files(window, cx),
            HealthEvent::LosslessCheck => self.open_lossless_check(window, cx),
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
