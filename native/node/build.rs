fn main() {
    napi_build::setup();

    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/macos_backdrop.m");
        cc::Build::new()
            .file("src/macos_backdrop.m")
            .flag("-fobjc-arc")
            .compile("playhead_macos_backdrop");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=QuartzCore");
    }
}
