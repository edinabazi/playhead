//! Embeds the app icon in the Windows executable. GPUI loads icon resource 1 from the running
//! module for the window, the taskbar and Alt-Tab, and Explorer shows it for `Playhead.exe`;
//! without it all of them fall back to the generic program icon.

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    // native/app → the repository root, where `resources/` lives.
    let repo_root = manifest_dir
        .parent()
        .and_then(|native| native.parent())
        .expect("native/app sits two levels under the repository root");
    let icon = repo_root.join("resources").join("playhead.ico");
    assert!(icon.exists(), "missing app icon at {}", icon.display());
    println!("cargo:rerun-if-changed={}", icon.display());

    // The resource script is written next to the build output so it can name the icon by an
    // absolute path; `rc` reads backslashes in a string as escapes.
    let script = PathBuf::from(env::var("OUT_DIR").expect("set by Cargo")).join("playhead.rc");
    let icon_path = icon.display().to_string().replace('\\', "\\\\");
    fs::write(&script, format!("1 ICON \"{icon_path}\"\n")).expect("write playhead.rc");

    embed_resource::compile(&script, embed_resource::NONE)
        .manifest_required()
        .expect("embed the Windows app icon");
}
