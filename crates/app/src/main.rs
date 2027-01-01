#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod agent;
mod ble;
mod book;
mod card;
mod channels;
mod demo;
mod diary;
mod edit;
mod fleet;
mod install;
mod link;
#[allow(dead_code)] // the same file is in every app
mod mcp;
mod net;
mod newer;
mod one;
mod pipe;
mod settings;
mod tiles;
mod toast;
mod update;
mod usb;
mod wire;

use serde_json::{Value, json};
use tauri::{Manager, State, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder, utils::config::WindowEffectsConfig, window::{Color, Effect, EffectsBuilder}};
use windows_sys::Win32::{Globalization::GetUserDefaultUILanguage, System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LOAD_LIBRARY_SEARCH_USER_DIRS, SetDefaultDllDirectories}};

pub fn greek() -> bool { unsafe { GetUserDefaultUILanguage() & 0x3FF == 0x08 } }
/// Everything the page needs before it can draw.
#[tauri::command]
fn begin(kept: State<settings::Kept>) -> Value {
    json!({"windows_language": if greek() { "el" } else { "en" }, "version": env!("CARGO_PKG_VERSION"), "settings": kept.get(), "demo": std::env::var_os("MESHZ_DEMO").is_some()})
}
#[tauri::command]
fn set_look(window: WebviewWindow, theme: String, glass: String) -> Result<(), String> {
    let t = match theme.as_str() { "light" => Some(Theme::Light), "dark" => Some(Theme::Dark), _ => None };
    let fx: Option<WindowEffectsConfig> = (glass != "solid").then(|| EffectsBuilder::new().effect(Effect::Acrylic).build());
    window.set_theme(t).and_then(|_| window.set_effects(fx)).map_err(|e| e.to_string())
}
fn main() {
    // Before anything is loaded: a DLL lying beside a portable copy is never taken for one of Windows'.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS) };
    // For AI agents: only a messenger to the MeshZ that is open.
    if std::env::args().nth(1).as_deref() == Some("--mcp") { return mcp::run(agent::Messenger) }
    if tauri::webview_version().is_err() { return install::no_webview() }
    if let Some(a) = std::env::args().skip(1).find(|a| a == "--setup" || a == "--uninstall") { return install::run(a == "--uninstall") }
    let Some(first) = one::first("MeshZ", &settings::home()) else { return };
    let app = tauri::Builder::default()
        .manage(settings::Kept::load())
        .manage(fleet::Fleet::default())
        .invoke_handler(tauri::generate_handler![
            begin, set_look, settings::save_settings, tiles::tile, tiles::map_forget, link::card, link::talk_all, fleet::connect, fleet::disconnect, fleet::devices, fleet::pick, fleet::ports, fleet::forget_known, net::search_net, link::search, link::say, link::seen,
            link::look_change, link::make_change, link::backups, link::backup_now, link::backup_forget, link::look_back, link::make_back,
            link::look_channels, link::make_channels, link::share, link::share_copy, link::question, link::asks, link::range, link::places, link::places_forget, link::history,
            newer::update_look, newer::update_go, newer::update_stop, newer::update_page
        ])
        .setup(move |app| {
            let mut w = WebviewWindowBuilder::new(app.handle(), "main", WebviewUrl::App("index.html".into()));
            if let Some(d) = settings::portable() { w = w.data_directory(d.join("web")); }
            w.title("MeshZ").inner_size(1280.0, 760.0).min_inner_size(900.0, 580.0).decorations(false).transparent(true).background_color(Color(0, 0, 0, 0)).shadow(true).visible(false).center().build()?;
            fleet::run(app.handle());
            agent::serve(app.handle().clone());
            let a = app.handle().clone();
            first.listen(move || if let Some(w) = a.get_webview_window("main") { let _ = w.unminimize().and_then(|_| w.show()).and_then(|_| w.set_focus()); });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("MeshZ could not start");
    app.run(|app, e| if let tauri::RunEvent::Exit = e { app.state::<fleet::Fleet>().save(); toast::clear(); });
}
