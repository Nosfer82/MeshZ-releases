//! Windows' own notifications, while MeshZ is open but not in front. A click brings it there.
use crate::settings::{Kept, home};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use windows::{Data::Xml::Dom::XmlDocument, Foundation::TypedEventHandler, UI::Notifications::{ToastNotification, ToastNotificationManager}, Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW}, core::{HSTRING, Result}};

const ID: &str = "Nosfer82.MeshZ";
const ICON: &[u8] = include_bytes!("../icons/icon.ico");
/// A click is heard only while the notification itself is kept.
static SHOWN: Mutex<Vec<ToastNotification>> = Mutex::new(Vec::new());

fn safe(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).take(200).collect();
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}
fn words(greek: bool, what: &str, who: &str, text: &str) -> (String, String) {
    if what == "text" { return (who.into(), text.into()) }
    (if greek { "Νέος κόμβος στο δίκτυο" } else { "New node on the mesh" }.into(), who.into())
}
/// Two devices of the person can hear the same thing; it is told once.
fn told(what: &str, who: &str, text: &str) -> bool {
    static LAST: Mutex<Vec<(std::time::Instant, String)>> = Mutex::new(Vec::new());
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    l.retain(|x| x.0.elapsed().as_secs() < 60);
    let k = format!("{what}|{who}|{text}");
    if l.iter().any(|x| x.1 == k) { return true }
    l.push((std::time::Instant::now(), k));
    false
}
pub fn news(app: &AppHandle, what: &str, who: &str, text: &str) {
    let s = app.state::<Kept>().get();
    if !s.notify || app.get_webview_window("main").is_none_or(|w| w.is_focused().unwrap_or(false)) || told(what, who, text) { return }
    let greek = if s.language.is_empty() { crate::greek() } else { s.language == "el" };
    let (title, text) = words(greek, what, who, text);
    // Tests must not talk to the person at this PC.
    if std::env::var_os("MESHZ_DATA").is_some() {
        use std::io::Write;
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(home().join("toasts.txt")).and_then(|mut f| writeln!(f, "{title}|{text}"));
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || { let _ = show(&title, &text, move || if let Some(w) = app.get_webview_window("main") { let _ = w.unminimize(); let _ = w.set_focus(); }); });
}
fn set(name: &str, value: &str) {
    let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let _ = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{ID}")), &HSTRING::from(name), REG_SZ.0, Some(v.as_ptr().cast()), (v.len() * 2) as u32) };
}
fn show(title: &str, text: &str, click: impl Fn() + Send + 'static) -> Result<()> {
    let icon = home().join("icon.ico");
    if !icon.is_file() { let _ = std::fs::create_dir_all(home()).and_then(|()| std::fs::write(&icon, ICON)); }
    // Windows asks for a name and a picture under which it lists the program.
    set("DisplayName", "MeshZ"); set("IconUri", &icon.to_string_lossy());
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!("<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>", safe(title), safe(text))))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.Activated(&TypedEventHandler::new(move |_, _| { click(); Ok(()) }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(ID))?.Show(&toast)?;
    let mut all = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    all.push(toast);
    if all.len() > 20 { all.remove(0); }
    Ok(())
}
/// When MeshZ ends, old notifications would lead nowhere.
pub fn clear() {
    let mut all = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if !all.is_empty() { all.clear(); let _ = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&HSTRING::from(ID))); }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_strangers_write_stays_text() {
        assert_eq!(safe("<image src=\"x\"/>&'\n"), "&lt;image src=&quot;x&quot;/&gt;&amp;&apos;");
        assert!(!told("text", "A", "x") && told("text", "A", "x") && !told("text", "B", "x"));
        assert_eq!(words(true, "met", "Anna", ""), ("Νέος κόμβος στο δίκτυο".into(), "Anna".into()));
    }
}
