//! Several devices at the same time. Each has its own thread, messages and history; the window shows one of them.
use crate::{link::{self, Hub, RESTART, Tell, Way}, settings::{Kept, Known}, toast, usb::{self, Kind, Port}};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::{Arc, Mutex, MutexGuard, atomic::{AtomicBool, Ordering}}, time::Duration};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Clone)]
struct Device { key: String, way: Way, hub: Hub }
#[derive(Default)]
pub struct Fleet {
    all: Mutex<Vec<Device>>,
    /// The key of the one in the window.
    now: Mutex<String>,
    /// Taken off by the person: not connected again until the cable was out or they ask for it.
    let_go: Mutex<HashSet<String>>,
    ports: Mutex<Vec<Port>>,
    /// The list in the window is old.
    stale: AtomicBool,
}
fn open<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// Speaks for one device: only the one in the window is heard there, but news come from all.
#[derive(Clone)]
pub struct Voice { app: AppHandle, key: String }
impl Tell for Voice {
    /// The caller may hold its device's data, so no device is looked at here.
    fn tell(&self, what: &str, v: Value) {
        let f = self.app.state::<Fleet>();
        if matches!(what, "card" | "talk") { f.stale.store(true, Ordering::Relaxed); }
        let mine = *open(&f.now) == self.key;
        if mine || what == "written" { let _ = self.app.emit(what, v); }
    }
    /// On a thread of its own: it asks the window whether it is in front, and the window may be waiting for the data that the caller holds.
    fn news(&self, what: &str, who: &str, text: &str) { let (app, a, b, c) = (self.app.clone(), what.to_string(), who.to_string(), text.to_string()); std::thread::spawn(move || toast::news(&app, &a, &b, &c)); }
    fn tracking(&self) -> bool { self.app.state::<Kept>().get().keep_track }
    fn twice(&self, me: u32) -> bool { self.app.state::<Fleet>().earlier(&self.key, me) }
    fn known(&self, name: &str) {
        if self.key.starts_with("demo") { return }
        let (key, name) = (self.key.clone(), name.to_string());
        let _ = self.app.state::<Kept>().change(|s| { s.known.retain(|k| k.key != key); s.known.insert(0, Known { key, name }); s.known.truncate(20); });
    }
}
impl Fleet {
    pub fn now(&self) -> Hub { let k = open(&self.now).clone(); open(&self.all).iter().find(|d| d.key == k).map(|d| d.hub.clone()).unwrap_or_default() }
    pub fn voice(&self, app: &AppHandle) -> Voice { Voice { app: app.clone(), key: open(&self.now).clone() } }
    fn copy(&self) -> Vec<Device> { open(&self.all).clone() }
    /// Is the same device here already, in another way? The one that came first stays.
    fn earlier(&self, key: &str, me: u32) -> bool { me != 0 && self.copy().iter().take_while(|d| d.key != key).any(|d| d.hub.lock().card.me == me) }
    pub fn named(&self, name: &str) -> Option<Hub> { self.copy().into_iter().map(|d| d.hub).find(|h| h.lock().card.owner().is_some_and(|u| u.long_name == name)) }
    pub fn save(&self) { for d in self.copy() { let _ = d.hub.lock().card.diary.save(); } }
    pub fn list(&self) -> Value {
        let now = open(&self.now).clone();
        json!(self.copy().iter().map(|d| {
            let s = d.hub.lock();
            let v = (s.card.me != 0).then(|| s.card.brief());
            json!({"key": d.key, "by": by(&d.way), "at": at(&d.way), "state": if s.state.is_empty() { "off" } else { s.state }, "why": s.why, "now": d.key == now, "name": v.as_ref().map(|v| &v["name"]), "model": v.as_ref().map(|v| &v["model"]), "tracker": v.as_ref().map(|v| &v["tracker"]), "battery": v.as_ref().map(|v| &v["battery"]), "unread": s.card.book.notes.iter().filter(|n| !n.seen && !n.mine).count()})
        }).collect::<Vec<_>>())
    }
    fn add(&self, app: &AppHandle, way: Way, pin: Option<String>, show: bool) {
        let key = way.key();
        open(&self.let_go).remove(&key);
        let hub = { let mut a = open(&self.all); match a.iter().find(|d| d.key == key) { Some(d) => d.hub.clone(), None => { let hub = Hub::default(); a.push(Device { key: key.clone(), way: way.clone(), hub: hub.clone() }); hub } } };
        let first = { let mut n = open(&self.now); let first = n.is_empty(); if first || show { *n = key.clone(); } first || show };
        let demo = matches!(way, Way::Demo { .. });
        link::start(&hub, Arc::new(Voice { app: app.clone(), key }), way, pin, if demo { Duration::from_secs(2) } else { RESTART });
        self.stale.store(true, Ordering::Relaxed);
        if first { let _ = app.emit("picked", ()); }
    }
    fn drop_(&self, app: &AppHandle, key: &str) {
        let Some(d) = ({ let mut a = open(&self.all); a.iter().position(|d| d.key == key).map(|i| a.remove(i)) }) else { return };
        open(&self.let_go).insert(key.into());
        // To a voice that nobody hears any more.
        link::stop(&d.hub, &Voice { app: app.clone(), key: "-".into() });
        let next = self.copy().first().map(|d| d.key.clone()).unwrap_or_default();
        { let mut n = open(&self.now); if *n == key { *n = next; } }
        self.stale.store(true, Ordering::Relaxed);
        let _ = app.emit("picked", ());
    }
}
fn by(w: &Way) -> &'static str { match w { Way::Usb { .. } => "usb", Way::Ble { .. } => "ble", Way::Net { .. } => "net", Way::Demo { .. } => "demo" } }
fn at(w: &Way) -> String { match w { Way::Usb { port, .. } => port.clone(), Way::Ble { name, .. } => name.clone(), Way::Net { host } => host.clone(), Way::Demo { n } => format!("{n}") } }

/// Which cables are connected without asking: Meshtastic's own numbers, and those that answered before.
fn wanted(ports: &[Port], known: &[Known], here: &[String], let_go: &HashSet<String>) -> Vec<Way> {
    ports.iter().filter(|p| { let k = format!("usb:{}", p.id); !here.contains(&k) && !let_go.contains(&k) && (p.kind == Kind::Sure || p.kind == Kind::Maybe && !p.id.contains('@') && known.iter().any(|x| x.key == k)) }).map(|p| Way::Usb { port: p.port.clone(), id: p.id.clone() }).collect()
}
/// Watches the cables and keeps the list in the window fresh.
pub fn run(app: &AppHandle) {
    let f = app.state::<Fleet>();
    let demo = std::env::var("MESHZ_DEMO").ok();
    if let Some(n) = &demo { for n in 1..=n.parse().unwrap_or(1).clamp(1, 3) { f.add(app, Way::Demo { n }, None, false); } }
    let app = app.clone();
    std::thread::spawn(move || {
        let f = app.state::<Fleet>();
        for i in 0u32.. {
            if f.stale.swap(false, Ordering::Relaxed) { let _ = app.emit("devices", f.list()); }
            if i % 5 == 0 && demo.is_none() {
                let now = usb::ports();
                let changed = { let mut p = open(&f.ports); let c = *p != now; if c { *p = now.clone(); } c };
                if changed { let _ = app.emit("ports", &now); }
                // Out and in again counts as a new wish.
                open(&f.let_go).retain(|k| !k.starts_with("usb:") || now.iter().any(|p| format!("usb:{}", p.id) == *k));
                let s = app.state::<Kept>().get();
                if s.auto { let here: Vec<_> = f.copy().into_iter().map(|d| d.key).collect(); let go = open(&f.let_go).clone(); for w in wanted(&now, &s.known, &here, &go) { f.add(&app, w, None, false); } }
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    });
}
#[tauri::command]
pub fn devices(fleet: State<Fleet>) -> Value { fleet.list() }
#[tauri::command]
pub fn ports(fleet: State<Fleet>) -> Vec<Port> { open(&fleet.ports).clone() }
#[tauri::command]
pub fn connect(app: AppHandle, way: Way, pin: Option<String>, fleet: State<Fleet>) -> Result<(), String> {
    if let Way::Net { host } = &way { crate::net::host(host)?; }
    if matches!(way, Way::Demo { .. }) && std::env::var_os("MESHZ_DEMO").is_none() { return Err("not_allowed".into()) }
    fleet.add(&app, way, pin, true); Ok(())
}
#[tauri::command]
pub fn disconnect(app: AppHandle, key: Option<String>, fleet: State<Fleet>) { let k = key.unwrap_or_else(|| open(&fleet.now).clone()); fleet.drop_(&app, &k) }
#[tauri::command]
pub fn pick(app: AppHandle, key: String, fleet: State<Fleet>) { if open(&fleet.all).iter().any(|d| d.key == key) { *open(&fleet.now) = key; fleet.stale.store(true, Ordering::Relaxed); let _ = app.emit("picked", ()); } }
#[tauri::command]
pub fn forget_known(key: String, kept: State<Kept>) -> Result<(), String> { kept.change(|s| s.known.retain(|k| k.key != key)) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_printer_is_never_opened_by_itself() {
        let p = |id: &str, kind| Port { port: "COM3".into(), id: id.into(), kind, name: "".into() };
        let all = [p("239A:8029:AAAAAA", Kind::Sure), p("10C4:EA60:BBBBBB", Kind::Maybe), p("10C4:EA60:CCCCCC", Kind::Maybe), p("1A86:7523@COM3", Kind::Maybe), p("239A:0029:DDDDDD", Kind::Update)];
        let known = [Known { key: "usb:10C4:EA60:CCCCCC".into(), ..Default::default() }, Known { key: "usb:1A86:7523@COM3".into(), ..Default::default() }];
        let k = |here: &[String], go: &HashSet<String>| wanted(&all, &known, here, go).iter().map(Way::key).collect::<Vec<_>>();
        assert_eq!(k(&[], &HashSet::new()), ["usb:239A:8029:AAAAAA", "usb:10C4:EA60:CCCCCC"], "without a number of its own the chip could be anything");
        assert!(k(&["usb:239A:8029:AAAAAA".into()], &HashSet::from(["usb:10C4:EA60:CCCCCC".into()])).is_empty());
    }
    #[test]
    fn the_same_device_in_two_ways_is_noticed() {
        let f = Fleet::default();
        for (k, me) in [("a", 5), ("b", 6), ("c", 5)] { let hub = Hub::default(); hub.lock().card.me = me; open(&f.all).push(Device { key: k.into(), way: Way::Demo { n: 1 }, hub }); }
        assert!(!f.earlier("a", 5) && !f.earlier("b", 6) && f.earlier("c", 5));
        assert_eq!(f.list().as_array().unwrap().len(), 3);
    }
}
