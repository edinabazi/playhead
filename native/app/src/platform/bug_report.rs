//! Pre-fill the installed version and system when opening a GitHub bug report.

use gpui_kit::App;
use playhead_core::cache::encode_uri_component;

use crate::stores::updater::CURRENT_VERSION;

const NEW_ISSUE: &str = "https://github.com/edinabazi/playhead/issues/new";

/// Opens the bug form in the browser.
pub fn open(cx: &mut App) {
    cx.open_url(&url(CURRENT_VERSION));
}

fn url(version: &str) -> String {
    let platform = system();
    if version.contains("-beta") {
        return format!(
            "{NEW_ISSUE}?template=beta-bug.yml&version={}&platform={}",
            encode_uri_component(version),
            encode_uri_component(&platform),
        );
    }
    // The only issue form on main gives every report a [Beta] title.
    let body = format!(
        "### Playhead version\n\n{version}\n\n### System\n\n{platform}\n\n\
         ### What happened?\n\n\n\n### Steps to reproduce\n\n"
    );
    format!("{NEW_ISSUE}?labels=bug&body={}", encode_uri_component(&body))
}

/// The operating system and architecture, plus the desktop and display server on Linux, where
/// most window problems depend on them (GNOME on Wayland draws no title bar for us, X11 does).
fn system() -> String {
    let os = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    let mut system = format!("{os} ({})", std::env::consts::ARCH);
    if cfg!(target_os = "linux") {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
        let extra: Vec<&str> = [desktop.as_str(), session.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        if !extra.is_empty() {
            system.push_str(&format!(", {}", extra.join(" on ")));
        }
    }
    system
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_prefills_the_beta_form() {
        let url = url("1.0.0-beta.13");
        assert!(url.starts_with(
            "https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml&version="
        ));
        assert!(url.contains("version=1.0.0-beta.13"));
        assert!(url.contains("&platform="));
        assert!(!url.contains(' '), "spaces must be encoded: {url}");
    }

    #[test]
    fn stable_report_includes_version_and_system_without_the_beta_form() {
        let url = url("1.0.0");
        assert!(url.starts_with(&format!("{NEW_ISSUE}?labels=bug&body=")));
        assert!(url.contains("1.0.0"));
        assert!(url.contains(&encode_uri_component(&system())));
        assert!(!url.contains("beta"));
        assert!(!url.contains([' ', '\n']));
    }
}
