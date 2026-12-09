//! `playhead://` links on Linux for the AppImage and the tar.gz, which nothing installs: the
//! .deb puts `playhead.desktop` in /usr/share/applications, but these two run from wherever the
//! user left them. On each launch this writes a user `playhead.desktop` (same name, so it stands
//! in for the .deb's and keeps `StartupWMClass=playhead` for the dock) pointing at this copy, and
//! makes it the `x-scheme-handler/playhead` default, so SoundCloud's sign-in can come back.
//!
//! It is rewritten only when the copy moved, so a moved AppImage fixes itself on its next launch.

use std::path::{Path, PathBuf};

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const FILE_NAME: &str = "playhead.desktop";
const SCHEME_MIME: &str = "x-scheme-handler/playhead";
const AUDIO_MIMES: &str = "audio/mpeg;audio/flac;audio/x-flac;audio/wav;audio/x-wav;audio/mp4;audio/x-m4a;audio/aac;audio/ogg;audio/opus;audio/x-opus+ogg;audio/aiff;audio/x-aiff;audio/x-dsf;audio/x-dff";

/// Registers this copy in the background; does nothing for the .deb or a development build.
#[cfg(target_os = "linux")]
pub fn register() {
    let Some(exec) = launcher(
        std::env::var_os("APPIMAGE").map(PathBuf::from),
        std::env::current_exe().ok(),
    ) else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("playhead-desktop-entry".into())
        .spawn(move || {
            if let Err(error) = write_and_claim(&exec) {
                log::warn!("could not register playhead:// links: {error}");
            }
        });
}

#[cfg(target_os = "linux")]
fn write_and_claim(exec: &Path) -> std::io::Result<()> {
    use std::fs;
    use std::process::Command;

    let Some(data_home) = data_home() else {
        return Ok(());
    };
    let applications = data_home.join("applications");
    let icon_dir = data_home.join("icons/hicolor/512x512/apps");
    fs::create_dir_all(&applications)?;
    fs::create_dir_all(&icon_dir)?;

    let icon = icon_dir.join("playhead.png");
    let png: &[u8] = include_bytes!("../../../../resources/playhead-icon.png");
    if fs::read(&icon).ok().as_deref() != Some(png) {
        fs::write(&icon, png)?;
    }

    let entry = applications.join(FILE_NAME);
    let contents = desktop_entry(exec);
    let changed = fs::read_to_string(&entry).ok().as_deref() != Some(contents.as_str());
    if changed {
        fs::write(&entry, &contents)?;
        // Refreshes the MIME cache where the tool exists; harmless where it doesn't.
        let _ = Command::new("update-desktop-database")
            .arg(&applications)
            .status();
    }
    let current = Command::new("xdg-mime")
        .args(["query", "default", SCHEME_MIME])
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string());
    if changed || current.as_deref() != Some(FILE_NAME) {
        let _ = Command::new("xdg-mime")
            .args(["default", FILE_NAME, SCHEME_MIME])
            .status();
    }
    Ok(())
}

/// `$XDG_DATA_HOME`, or `~/.local/share`.
#[cfg(target_os = "linux")]
fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
}

/// What the entry should launch: the AppImage file itself (not the binary inside its mount,
/// which goes away on exit), or the tar.gz binary. None for the .deb (under /usr, already
/// registered) and for builds run from a Cargo `target` directory.
fn launcher(appimage: Option<PathBuf>, exe: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(appimage) = appimage.filter(|path| path.is_absolute()) {
        return Some(appimage);
    }
    let exe = exe?;
    let packaged =
        !exe.starts_with("/usr") && !exe.components().any(|part| part.as_os_str() == "target");
    packaged.then_some(exe)
}

fn desktop_entry(exec: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Name=Playhead\n\
         Comment=Local-first desktop music player\n\
         Exec={} %U\n\
         Icon=playhead\n\
         Type=Application\n\
         Categories=AudioVideo;Audio;Player;\n\
         MimeType={SCHEME_MIME};{AUDIO_MIMES};\n\
         StartupWMClass=playhead\n",
        quote_exec(&exec.to_string_lossy())
    )
}

/// Quotes a path for `Exec=` (Desktop Entry spec, "The Exec key"): inside double quotes, `"`,
/// `` ` ``, `$` and `\` take a backslash, and then every backslash is doubled again because the
/// value is itself an escaped string. `%` is doubled so it isn't read as a field code.
pub(crate) fn quote_exec(path: &str) -> String {
    let mut quoted = String::with_capacity(path.len() + 2);
    quoted.push('"');
    for ch in path.chars() {
        match ch {
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(ch);
            }
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(ch),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appimage_wins_over_the_binary_inside_its_mount() {
        let exec = launcher(
            Some("/home/me/Apps/Playhead.AppImage".into()),
            Some("/tmp/.mount_PlayhXYZ/usr/bin/Playhead".into()),
        );
        assert_eq!(exec, Some("/home/me/Apps/Playhead.AppImage".into()));
    }

    #[test]
    fn tar_gz_registers_but_deb_and_cargo_builds_do_not() {
        let tarball = Some("/home/me/Playhead-1.0.0-linux-x64/Playhead".into());
        assert_eq!(launcher(None, tarball.clone()), tarball);
        assert_eq!(launcher(None, Some("/usr/bin/playhead".into())), None);
        assert_eq!(
            launcher(
                None,
                Some("/home/me/playhead/native/target/release/Playhead".into())
            ),
            None
        );
        assert_eq!(launcher(Some("relative.AppImage".into()), None), None);
    }

    #[test]
    fn exec_is_quoted_per_the_desktop_entry_spec() {
        assert_eq!(
            quote_exec("/home/me/Play head.AppImage"),
            "\"/home/me/Play head.AppImage\""
        );
        assert_eq!(quote_exec("/a/$b\"c`d"), "\"/a/\\\\$b\\\\\"c\\\\`d\"");
        assert_eq!(quote_exec("/a\\b"), "\"/a\\\\\\\\b\"");
        assert_eq!(quote_exec("/100%/x"), "\"/100%%/x\"");
    }

    #[test]
    fn entry_names_the_scheme_audio_mimes_and_window_class() {
        let entry = desktop_entry(Path::new("/opt/Playhead.AppImage"));
        assert!(entry.contains("Exec=\"/opt/Playhead.AppImage\" %U\n"));
        assert!(entry.contains("MimeType=x-scheme-handler/playhead;audio/mpeg;"));
        assert!(entry.contains("audio/flac;"));
        assert!(entry.contains("audio/opus;"));
        assert!(entry.contains("StartupWMClass=playhead\n"));
    }
}
