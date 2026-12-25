fn main() {
    println!("cargo:rerun-if-changed=src/audio.c");
    cc::Build::new().file("src/audio.c").compile("atrium_audio");
    println!("cargo:rustc-link-lib=framework=CoreAudio");
    println!("cargo:rustc-link-lib=framework=CoreFoundation");
    tauri_build::build()
}
