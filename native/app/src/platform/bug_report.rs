//! "Report a bug": opens the GitHub beta bug form (`.github/ISSUE_TEMPLATE/beta-bug.yml` on main)
//! with the version and system already filled in, since those are what a beta report most often
//! leaves out. Issue forms take a field's value from a query parameter named after its `id`.

use gpui_kit::App;
use playhead_core::cache::encode_uri_component;

use crate::stores::updater::CURRENT_VERSION;

const NEW_ISSUE: &str = "https://github.com/edinabazi/playhead/issues/new";

/// Opens the bug form in the browser.
pub fn open(cx: &mut App) {
    cx.open_url(&url());
}

fn url() -> String {
    format!(
        "{NEW_ISSUE}?template=beta-bug.yml&version={}&platform={}",
        encode_uri_component(CURRENT_VERSION),
        encode_uri_component(&system()),
    )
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
        let url = url();
        assert!(url.starts_with(
            "https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml&version="
        ));
        assert!(url.contains(&format!(
            "version={}",
            encode_uri_component(CURRENT_VERSION)
        )));
        assert!(url.contains("&platform="));
        assert!(!url.contains(' '), "spaces must be encoded: {url}");
    }
}
