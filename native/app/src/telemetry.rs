//! Fire-and-forget anonymous telemetry helpers for the GPUI app.
//!
//! Strictly anonymous: never sends track titles, artists, file paths, folder names, server URLs,
//! usernames, or search queries — only feature names, enum modes, booleans, and bucketed counts.

use std::collections::BTreeMap;
use std::time::Duration;

use gpui_kit::{App, Entity};
use playhead_core::telemetry as core;
use playhead_model::settings::{LibraryMode, ThemePreference};
use serde_json::Value;

use crate::stores::{IntegrationsStore, LibraryStore};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Buckets total track count so library size trends are visible without fingerprinting libraries.
pub fn track_count_bucket(count: u64) -> &'static str {
    match count {
        0 => "0",
        1..=100 => "1-100",
        101..=1_000 => "101-1000",
        1_001..=10_000 => "1001-10000",
        _ => "10000+",
    }
}

/// Tracks `app_installed` (once) and `app_opened` (with an anonymous feature/config snapshot)
/// ~1.5 s after launch, matching Electron.
pub fn track_launch(
    library: Entity<LibraryStore>,
    integrations: Entity<IntegrationsStore>,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(1500))
            .await;
        let maybe_launch = library.read_with(cx, |lib, cx| {
            let shell = lib.shell();
            if !shell.settings.telemetry.enabled {
                return None;
            }
            let s = &shell.settings;
            let summary = lib.summary();
            let int = integrations.read(cx);
            let library_mode = match s.library.mode {
                LibraryMode::Library => "library",
                LibraryMode::Folder => "folder",
            };
            let theme = match s.appearance.theme {
                ThemePreference::Auto => "auto",
                ThemePreference::Light => "light",
                ThemePreference::Dark => "dark",
                ThemePreference::Desktop => "desktop",
            };
            let launch_props = props([
                ("library_mode", Value::from(library_mode)),
                ("theme", Value::from(theme)),
                (
                    "track_count_bucket",
                    Value::from(track_count_bucket(summary.track_count)),
                ),
                ("folder_count", Value::from(shell.folders.len())),
                ("has_playlists", Value::from(!shell.playlists.is_empty())),
                (
                    "has_smart_playlists",
                    Value::from(!shell.smart_playlists.is_empty()),
                ),
                ("has_tags", Value::from(!shell.tags.is_empty())),
                (
                    "has_network_sources",
                    Value::from(!lib.network_servers().is_empty()),
                ),
                ("lastfm_connected", Value::from(int.lastfm().connected)),
                (
                    "soundcloud_connected",
                    Value::from(int.soundcloud().connected),
                ),
                ("discord_enabled", Value::from(s.discord.enabled)),
                ("equalizer_enabled", Value::from(s.playback.equalizer.enabled)),
                ("normalize_volume", Value::from(s.playback.normalize_volume)),
                ("exclusive_mode", Value::from(s.playback.exclusive_mode)),
                (
                    "crossfeed_enabled",
                    Value::from(s.playback.crossfeed_enabled),
                ),
                (
                    "crossfade_enabled",
                    Value::from(s.playback.crossfade_seconds > 0.0),
                ),
                ("menu_bar_icon", Value::from(s.general.menu_bar_icon)),
                (
                    "keep_playing_on_close",
                    Value::from(s.general.keep_playing_on_close),
                ),
                ("lyrics_enabled", Value::from(s.appearance.tools.lyrics)),
                (
                    "level_meters_enabled",
                    Value::from(s.appearance.tools.level_meters),
                ),
            ]);
            Some((lib.paths().telemetry_state(), launch_props))
        });
        let Some((path, launch_props)) = maybe_launch else {
            return;
        };
        cx.background_executor()
            .spawn(async move { core::track_app_launch(&path, APP_VERSION, &launch_props) })
            .detach();
    })
    .detach();
}

/// Tracks a named event on a background thread when `settings.telemetry.enabled` is true.
pub fn track(
    library: &Entity<LibraryStore>,
    event: &'static str,
    properties: BTreeMap<String, Value>,
    cx: &App,
) {
    let lib = library.read(cx);
    if !lib.shell().settings.telemetry.enabled {
        return;
    }
    let path = lib.paths().telemetry_state();
    cx.background_executor()
        .spawn(async move {
            let _ = core::track_event(&path, event, APP_VERSION, &properties);
        })
        .detach();
}

/// Convenience builder for a small list of `(key, Value)` properties.
pub fn props(items: impl IntoIterator<Item = (&'static str, Value)>) -> BTreeMap<String, Value> {
    items
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
}
