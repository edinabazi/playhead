//! General: what Playhead shares. Updates are checked by hand from the Playhead menu until
//! there is an updater to set up here.

use gpui_kit::Context;

use super::toggle;
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{section, switch, Section};

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    let settings = this.saved(cx).clone();
    vec![section(
        "Privacy",
        vec![switch(
            "telemetry",
            "Share anonymous usage",
            "App opens and feature use. Nothing from your library",
            settings.telemetry.enabled,
            toggle(cx, |s, on| s.telemetry.enabled = on),
        )
        .also("telemetry analytics")],
    )]
}
