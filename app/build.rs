//! With the `tauri` feature: the Tauri build step, reading the packaged
//! config `tauri.conf.json` beside this crate's manifest. Without it: nothing.

fn main() {
    println!("cargo:rerun-if-changed=tauri.conf.json");
    #[cfg(feature = "tauri")]
    tauri_build::try_build(tauri_build::Attributes::new()).expect("tauri build script");
}
