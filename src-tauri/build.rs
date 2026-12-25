fn main() {
    println!("cargo:rerun-if-changed=src/audio.c");
    println!("cargo:rerun-if-changed=src/overlay_mac.m");
    cc::Build::new().file("src/audio.c").compile("atrium_audio");
    cc::Build::new()
        .file("src/overlay_mac.m")
        .flag("-fobjc-arc")
        .compile("atrium_overlay");
    println!("cargo:rustc-link-lib=framework=CoreAudio");
    println!("cargo:rustc-link-lib=framework=CoreFoundation");
    println!("cargo:rustc-link-lib=framework=Cocoa");
    println!("cargo:rustc-link-lib=framework=Carbon");
    tauri_build::build()
}
