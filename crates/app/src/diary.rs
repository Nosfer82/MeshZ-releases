//! What the card measured over time, and where it was. Everything stays on this PC; places are locked for this user.
use crate::{edit::guard, settings::{home, put}};
use meshtastic::protobufs as pb;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;

/// Short names, because there are many of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Point {
    pub t: u64,
    #[serde(skip_serializing_if = "Option::is_none")] pub b: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub v: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub c: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub l: Option<f32>,
}
/// One place of the range test: how many answered there, and the best signal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spot { pub t: u64, pub lat: i32, pub lon: i32, pub n: u32, pub best: Option<f32> }
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Open { points: Vec<Point>, signals: Vec<(u64, u32, f32)> }
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Locked { track: Vec<(u64, i32, i32)>, spots: Vec<Spot> }
#[derive(Default)]
pub struct Diary { me: u32, keep: bool, open: Open, locked: Locked, pub tracking: bool, dirty: bool, places: bool }

const DAYS: u64 = 30 * 86400;

impl Diary {
    pub fn open(me: u32, keep: bool) -> Self {
        let mut d = Self { me, keep, ..Default::default() };
        if keep {
            d.open = fs::read(d.file("history", "json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            d.locked = fs::read(d.file("places", "locked")).ok().and_then(|b| guard(&b, false).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        }
        if std::env::var_os("MESHZ_DEMO").is_some() { d.example() }
        d
    }
    /// A made-up day and a walk in the open sea, for the pretend card in the window.
    fn example(&mut self) {
        let now = crate::card::now();
        for i in 0..288u64 { let (t, x) = (now - 86400 + i * 300, i as f32 / 288.0); if (130..150).contains(&i) { continue }
            self.open.points.push(Point { t, b: Some((100.0 - 40.0 * x) as u32), v: Some(4.15 - 0.35 * x + 0.01 * (i as f32).sin()), ..Default::default() });
            self.open.points.push(Point { t: t + 9, c: Some(21.0 + 5.0 * (x * 6.0).sin()), l: Some((60.0 * (x * 6.0).sin()).max(0.0)), ..Default::default() });
            for (n, a) in [(12, 6.0), (11, -5.0)] { if i % 3 == 0 { self.open.signals.push((t, n, a + 3.0 * (i as f32 * 0.7 + n as f32).sin())) } } }
        for i in 0..40i32 { self.locked.track.push((now - 7200 + i as u64 * 120, 340_000_000 - 9_000 * i, 249_000_000 + (60_000.0 * (i as f32 / 6.0).sin()) as i32)); }
        for i in 0..8usize { let p = self.locked.track[i * 5]; self.locked.spots.push(Spot { t: p.0, lat: p.1, lon: p.2, n: [2, 2, 1, 1, 0, 0, 1, 2][i], best: Some(1.0) }); }
    }
    fn file(&self, what: &str, end: &str) -> std::path::PathBuf { home().join(format!("{what}-{:08x}.{end}", self.me)) }
    pub fn save(&mut self) -> Result<(), String> {
        if !self.keep || self.me == 0 { return Ok(()) }
        if std::mem::take(&mut self.dirty) { self.thin(crate::card::now()); put(&self.file("history", "json"), &serde_json::to_vec(&self.open).unwrap())? }
        if std::mem::take(&mut self.places) { put(&self.file("places", "locked"), &guard(&serde_json::to_vec(&self.locked).unwrap(), true)?)? }
        Ok(())
    }
    /// After two days one value for a quarter of an hour is enough, after a month none.
    fn thin(&mut self, now: u64) {
        let mut last = (0, 0);
        self.open.points.retain(|p| { if p.t + DAYS < now { return false } if p.t + 2 * 86400 > now { return true } let q = p.t / 900; let k = u8::from(p.b.is_some()); let seen = if k == 1 { &mut last.0 } else { &mut last.1 }; let keep = *seen != q; *seen = q; keep });
        self.open.signals.retain(|s| s.0 + DAYS > now);
        let n = self.open.signals.len(); if n > 20000 { self.open.signals.drain(..n - 20000); }
        let n = self.locked.track.len(); if n > 20000 { self.locked.track.drain(..n - 20000); }
    }
    pub fn power(&mut self, t: u64, m: &pb::DeviceMetrics) {
        if self.open.points.iter().rev().find(|p| p.b.is_some()).is_some_and(|p| p.t.abs_diff(t) < 50) { return }
        // Above 100 means: on the cable.
        if let Some(b) = m.battery_level { self.open.points.push(Point { t, b: Some(b), v: m.voltage, ..Default::default() }); self.dirty = true; }
    }
    pub fn air(&mut self, t: u64, e: &pb::EnvironmentMetrics) {
        if self.open.points.iter().rev().find(|p| p.b.is_none()).is_some_and(|p| p.t.abs_diff(t) < 50) { return }
        if e.temperature.is_some() || e.lux.is_some() { self.open.points.push(Point { t, c: e.temperature, l: e.lux, ..Default::default() }); self.dirty = true; }
    }
    pub fn signal(&mut self, t: u64, node: u32, snr: f32) {
        if self.open.signals.iter().rev().take(50).any(|s| s.1 == node && s.0.abs_diff(t) < 50) { return }
        self.open.signals.push((t, node, snr)); self.dirty = true;
    }
    /// Only when the card found a new place itself, and only a real step or a new hour.
    pub fn place(&mut self, p: &pb::Position) {
        let (Some(a), Some(o)) = (p.latitude_i, p.longitude_i) else { return };
        if !self.tracking || (a == 0 && o == 0) || p.time == 0 || crate::card::about(p).is_some() { return }
        let t = p.time as u64;
        if let Some(l) = self.locked.track.last() { let m = crate::card::km((l.1 as f64 * 1e-7, l.2 as f64 * 1e-7), (a as f64 * 1e-7, o as f64 * 1e-7)) * 1000.0; if t <= l.0 || (m < 15.0 && t < l.0 + 3600) { return } }
        self.locked.track.push((t, a, o)); self.places = true;
    }
    pub fn spot(&mut self, s: Spot) { self.locked.spots.push(s); self.places = true; }
    pub fn forget_places(&mut self) -> Result<(), String> {
        self.locked = Locked::default(); self.places = false;
        let f = self.file("places", "locked");
        if self.keep && f.exists() { fs::remove_file(f).map_err(|_| "no_write")? }
        Ok(())
    }
    pub fn view(&self, since: u64) -> Value {
        json!({"points": self.open.points.iter().filter(|p| p.t >= since).collect::<Vec<_>>(), "signals": self.open.signals.iter().filter(|s| s.0 >= since).collect::<Vec<_>>()})
    }
    pub fn places(&self) -> Value {
        json!({"track": self.locked.track.iter().map(|(t, a, o)| (t, *a as f64 * 1e-7, *o as f64 * 1e-7)).collect::<Vec<_>>(), "spots": self.locked.spots.iter().map(|s| json!({"t": s.t, "lat": s.lat as f64 * 1e-7, "lon": s.lon as f64 * 1e-7, "n": s.n, "best": s.best})).collect::<Vec<_>>()})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_a_track_only_when_asked_and_only_real_steps() {
        let mut d = Diary::default();
        let p = |time, a| pb::Position { latitude_i: Some(a), longitude_i: Some(250_000_000), time, ..Default::default() };
        d.place(&p(1000, 350_000_000)); assert_eq!(d.locked.track.len(), 0);
        d.tracking = true;
        d.place(&pb::Position { precision_bits: 13, ..p(900, 350_000_000) });
        for (t, a) in [(1000, 350_000_000), (1060, 350_000_100), (1120, 350_010_000), (1120, 350_090_000), (0, 351_000_000), (4800, 350_010_000)] { d.place(&p(t, a)); }
        assert_eq!(d.locked.track.iter().map(|x| x.0).collect::<Vec<_>>(), [1000, 1120, 4800]);
    }
    #[test]
    fn old_values_get_fewer_and_go() {
        let mut d = Diary::default(); let now = 100 * 86400;
        for i in 0..60 { d.power(now - 3 * 86400 + i * 60, &pb::DeviceMetrics { battery_level: Some(50), ..Default::default() }); d.power(now - 3600 + i * 60, &pb::DeviceMetrics { battery_level: Some(50), ..Default::default() }); }
        d.open.points.sort_by_key(|p| p.t); d.open.points.insert(0, Point { t: now - 40 * 86400, b: Some(1), ..Default::default() });
        d.thin(now); assert_eq!(d.open.points.len(), 4 + 60);
    }
    #[test]
    fn places_are_locked_on_the_disk() {
        let dir = tempfile::tempdir().unwrap(); let _one = crate::settings::test_home(dir.path());
        let mut d = Diary::open(7, true); d.spot(Spot { t: 5, lat: 345_678_901, lon: 1, n: 2, best: Some(1.5) }); d.save().unwrap();
        let raw = fs::read(d.file("places", "locked")).unwrap(); assert!(!raw.windows(9).any(|w| w == b"345678901"));
        assert_eq!(Diary::open(7, true).locked.spots, d.locked.spots);
        d.forget_places().unwrap(); assert!(!d.file("places", "locked").exists());
    }
}
