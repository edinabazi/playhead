//! A minimal stderr logger. `RUST_LOG=info` (or `debug`, `trace`, `warn`, `error`) picks the
//! level; warnings and errors show by default.
//!
//! The level applies to Playhead's own crates and to GPUI, whose renderer logs which graphics
//! adapters it found and why each one failed: the first thing to read when a window stays blank.
//! Other dependencies (wgpu, networking, audio) are noisy below warnings, so they show only
//! warnings and errors.

use log::{Level, LevelFilter, Log, Metadata, Record};

struct StderrLogger {
    level: LevelFilter,
}

impl Log for StderrLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        shows(metadata.target(), metadata.level(), self.level)
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "[{}] {}: {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

/// Whether a record from `target` at `level` is shown when the chosen level is `chosen`.
fn shows(target: &str, level: Level, chosen: LevelFilter) -> bool {
    let followed = ["playhead", "Playhead", "gpui"]
        .iter()
        .any(|prefix| target.starts_with(prefix));
    let ceiling = if followed {
        chosen
    } else {
        chosen.min(LevelFilter::Warn)
    };
    level <= ceiling
}

fn level_from(value: Option<&str>) -> LevelFilter {
    match value.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("error") => LevelFilter::Error,
        Some("info") => LevelFilter::Info,
        Some("debug") => LevelFilter::Debug,
        Some("trace") => LevelFilter::Trace,
        _ => LevelFilter::Warn,
    }
}

pub fn init() {
    let level = level_from(std::env::var("RUST_LOG").ok().as_deref());
    let logger = Box::leak(Box::new(StderrLogger { level }));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(level);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpui_follows_the_chosen_level() {
        assert!(shows(
            "gpui_pre_wgpu::wgpu_context",
            Level::Info,
            LevelFilter::Info
        ));
        assert!(shows("playhead_app::main", Level::Info, LevelFilter::Info));
        assert!(!shows(
            "gpui_pre_wgpu::wgpu_context",
            Level::Info,
            LevelFilter::Warn
        ));
    }

    #[test]
    fn other_crates_show_only_warnings_and_errors() {
        assert!(!shows("wgpu_hal::vulkan", Level::Info, LevelFilter::Trace));
        assert!(shows("wgpu_hal::vulkan", Level::Warn, LevelFilter::Info));
        assert!(!shows("wgpu_hal::vulkan", Level::Warn, LevelFilter::Error));
    }

    #[test]
    fn reads_the_level() {
        assert_eq!(level_from(Some("INFO")), LevelFilter::Info);
        assert_eq!(level_from(Some("debug")), LevelFilter::Debug);
        assert_eq!(level_from(Some("gpui=info")), LevelFilter::Warn);
        assert_eq!(level_from(None), LevelFilter::Warn);
    }
}
