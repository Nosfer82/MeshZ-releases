use serde::{Deserialize, Serialize};
use std::{fs, path::{Path, PathBuf}, sync::Mutex};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// "", "el" or "en"; empty follows Windows.
    pub language: String,
    /// "", "light" or "dark"; empty follows Windows.
    pub theme: String,
    /// "tinted", "clear" or "solid"
    pub glass: String,
    /// "win" or "mac"
    pub window_buttons: String,
    /// Pictures of the map from openstreetmap.org. Off until the person switches it on.
    pub map_online: bool,
    /// Connect by itself when the card is on the cable.
    pub auto: bool,
    /// Windows shows new messages and new nodes while the window is not in front.
    pub notify: bool,
    /// Agents (`--mcp`) may read; they can never send or change.
    pub agents: bool,
    /// Where the card was, kept on this PC. Off until the person switches it on.
    pub keep_track: bool,
    /// Devices that answered once, the last one first.
    pub known: Vec<Known>,
    /// Ask GitHub once a day for a new version; when that was last, and the version that the person does not want.
    pub updates: bool,
    pub looked: u64,
    pub skipped: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Known { /** as in link.rs, `Way::key` */ pub key: String, pub name: String }
impl Default for Settings {
    fn default() -> Self { Self { language: "".into(), theme: "".into(), glass: "tinted".into(), window_buttons: "win".into(), map_online: false, auto: true, notify: true, agents: true, keep_track: false, known: vec![], updates: true, looked: 0, skipped: "".into() } }
}

/// The folder for everything MeshZ remembers, when it is carried along: a file named "portable" lies beside the program.
pub fn portable() -> Option<PathBuf> {
    let d = std::env::current_exe().ok()?.parent()?.to_path_buf();
    d.join("portable").is_file().then(|| d.join("data"))
}
pub fn home() -> PathBuf {
    std::env::var_os("MESHZ_DATA").map(PathBuf::from).or_else(portable).unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("MeshZ"))
}
/// Whole or not at all: a power cut never leaves half a file.
pub fn put(file: &Path, bytes: &[u8]) -> Result<(), String> {
    let part = file.with_extension("part");
    file.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&part, bytes)).and_then(|()| fs::rename(&part, file)).map_err(|_| "no_write".into())
}

pub struct Kept(pub Mutex<Settings>);
impl Kept {
    /// A missing or broken file means the defaults, never a refusal to start.
    pub fn load() -> Self { Self(Mutex::new(fs::read(home().join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default())) }
    pub fn get(&self) -> Settings { self.0.lock().unwrap().clone() }
    pub fn change(&self, f: impl FnOnce(&mut Settings)) -> Result<(), String> { let mut s = self.0.lock().unwrap(); f(&mut s); put(&home().join("settings.json"), &serde_json::to_vec_pretty(&*s).unwrap()) }
}
#[tauri::command]
pub fn save_settings(settings: Settings, kept: tauri::State<Kept>) -> Result<(), String> {
    // The page does not know which devices were added meanwhile.
    kept.change(|s| { let known = std::mem::take(&mut s.known); *s = Settings { known, ..settings }; })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_and_missing_fields_are_fine() {
        let s: Settings = serde_json::from_str(r#"{"theme":"dark","future":1}"#).unwrap();
        assert_eq!(s, Settings { theme: "dark".into(), ..Default::default() });
        assert!(!s.map_online && !s.keep_track);
    }
}
/// Tests that write get a folder of their own, one after the other.
#[cfg(test)]
pub fn test_home(d: &Path) -> std::sync::MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    unsafe { std::env::set_var("MESHZ_DATA", d) }
    g
}
