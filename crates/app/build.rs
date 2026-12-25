fn main() {
    println!("cargo::rerun-if-changed=ui");
    println!("cargo::rerun-if-changed=app.manifest");
    // Tauri's own manifest, and long paths.
    let windows = tauri_build::WindowsAttributes::new().app_manifest(include_str!("app.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows)).expect("tauri-build");
}
