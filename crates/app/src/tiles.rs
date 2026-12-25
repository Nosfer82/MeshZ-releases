//! Pictures of the map from OpenStreetMap, only when the person switched them on. Kept for two weeks, as its rules ask.
use crate::settings::{Kept, home, put};
use std::{fs, io::Read, time::Duration};
use tauri::{State, ipc::Response};

#[tauri::command(async)]
pub fn tile(z: u32, x: u32, y: u32, kept: State<Kept>) -> Result<Response, String> {
    if !kept.get().map_online { return Err("map_off".into()) }
    if z > 18 || x >= 1 << z || y >= 1 << z { return Err("map_off".into()) }
    let file = home().join("map").join(format!("{z}-{x}-{y}.png"));
    let old = fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if old.is_some_and(|t| t < Duration::from_secs(14 * 86400)) && let Ok(b) = fs::read(&file) { return Ok(Response::new(b)) }
    match fetch(z, x, y) { Ok(b) => { let _ = put(&file, &b); Ok(Response::new(b)) } Err(e) => fs::read(&file).map(Response::new).map_err(|_| e) }
}
fn fetch(z: u32, x: u32, y: u32) -> Result<Vec<u8>, String> {
    let r = ureq::get(format!("https://tile.openstreetmap.org/{z}/{x}/{y}.png")).header("User-Agent", concat!("MeshZ/", env!("CARGO_PKG_VERSION"), " (desktop app)")).config().timeout_global(Some(Duration::from_secs(12))).build().call().map_err(|_| "no_map")?;
    let mut b = vec![];
    r.into_body().into_reader().take(2_000_000).read_to_end(&mut b).map_err(|_| "no_map")?;
    if b.starts_with(b"\x89PNG") { Ok(b) } else { Err("no_map".into()) }
}
/// The kept pictures show where the person looked.
#[tauri::command]
pub fn map_forget() -> Result<(), String> {
    let d = home().join("map");
    if !d.exists() { return Ok(()) }
    fs::remove_dir_all(d).map_err(|_| "no_write".into())
}
