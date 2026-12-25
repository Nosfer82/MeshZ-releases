//! Settings of the card: what would change, the copy that is kept first, and the writing.
use crate::{card::{Card, FACTORY_PIN, config_kind, module_kind, now}, settings::{home, put}};
use meshtastic::{Message, protobufs::{self as pb, admin_message::PayloadVariant as A, config::PayloadVariant as C, module_config::PayloadVariant as M}};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use windows::Win32::{Foundation::{HLOCAL, LocalFree}, Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData}};

/// What the person wants different; nothing means: leave it.
#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wish { pub long: Option<String>, pub short: Option<String>, pub sound: Option<bool>, pub every: Option<u32>, pub sensors: Option<bool>, pub pin: Option<String> }

#[derive(Default)]
pub struct Plan { /** name, before, after */ pub rows: Vec<(String, Value, Value)>, pub parts: Vec<A> }

fn may_write(c: &Card) -> Result<(), String> {
    if !c.complete { Err("not_connected".into()) } else if c.newer { Err("newer".into()) } else { Ok(()) }
}
fn name(s: &str, most: usize) -> Result<String, String> {
    let s = s.trim();
    if s.is_empty() || s.chars().any(char::is_control) { return Err("bad_name".into()) }
    if s.len() > most { return Err("long_name".into()) }
    Ok(s.into())
}
/// Empty when the card is already as wished; so the same call also checks the result.
pub fn plan(c: &Card, w: &Wish) -> Result<Plan, String> {
    may_write(c)?;
    let mut p = Plan::default();
    let was = c.settings();
    let mut row = |k: &str, after: Value| { let b = was[k].clone(); if b == after { false } else { p.rows.push((k.into(), b, after)); true } };
    let mut u = c.owner().cloned().ok_or("not_connected")?;
    let mut names = false;
    if let Some(s) = &w.long { let s = name(s, 39)?; if row("long", json!(s)) { u.long_name = s; names = true } }
    if let Some(s) = &w.short { let s = name(s, 4)?; if row("short", json!(s)) { u.short_name = s; names = true } }
    let mut parts = vec![];
    if names { parts.push(A::SetOwner(u)) }
    if let Some(on) = w.sound && row("sound", json!(on)) {
        let mut x = c.alerts().cloned().ok_or("no_part")?;
        x.alert_message_buzzer = on;
        if on { x.enabled = true; /* only this card needs it; others may have a simple buzzer */ if c.about.as_ref().is_some_and(|a| a.hw_model == pb::HardwareModel::TrackerT1000E as i32) { x.use_pwm = true } }
        parts.push(A::SetModuleConfig(pb::ModuleConfig { payload_variant: Some(M::ExternalNotification(x)) }));
    }
    if let Some(n) = w.every {
        // Not more often than every five minutes: the air belongs to everyone.
        if !(300..=86400).contains(&n) { return Err("bad_time".into()) }
        if row("every", json!(n)) {
            let mut x = *c.position().ok_or("no_part")?;
            x.position_broadcast_secs = n;
            parts.push(A::SetConfig(pb::Config { payload_variant: Some(C::Position(x)) }));
        }
    }
    if let Some(on) = w.sensors && row("sensors", json!(on)) {
        let mut x = *c.telemetry().ok_or("no_part")?;
        x.environment_measurement_enabled = on;
        parts.push(A::SetModuleConfig(pb::ModuleConfig { payload_variant: Some(M::Telemetry(x)) }));
    }
    if let Some(pin) = &w.pin {
        let n: u32 = pin.parse().ok().filter(|n| pin.len() == 6 && (100_000..=999_999).contains(n) && *n != FACTORY_PIN).ok_or("bad_pin")?;
        let mut x = *c.bluetooth().ok_or("no_part")?;
        let fixed = pb::config::bluetooth_config::PairingMode::FixedPin as i32;
        if x.fixed_pin != n || x.mode != fixed {
            p.rows.push(("pin".into(), was["pin"].clone(), json!("own")));
            x.fixed_pin = n; x.mode = fixed;
            parts.push(A::SetConfig(pb::Config { payload_variant: Some(C::Bluetooth(x)) }));
        }
    }
    p.parts = parts;
    Ok(p)
}

// ---- copies

/// Everything that can be set, except the card's private key and who may manage it.
#[derive(Serialize, Deserialize)]
struct Copy { format: u32, time: u64, card: u32, name: String, why: String, firmware: String, user: Vec<u8>, config: Vec<Vec<u8>>, module: Vec<Vec<u8>>, channels: Vec<Vec<u8>> }

fn folder() -> PathBuf { home().join("backups") }
/// Locked with Windows' own protection: only this user on this PC can open it. It holds the keys of the channels.
pub fn guard(b: &[u8], lock: bool) -> Result<Vec<u8>, String> {
    let give = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
    let mut got = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if lock { CryptProtectData(&give, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut got) } else { CryptUnprotectData(&give, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut got) }.map_err(|_| "bad_copy")?;
        let v = std::slice::from_raw_parts(got.pbData, got.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(got.pbData.cast())));
        Ok(v)
    }
}
pub fn keep(c: &Card, why: &str) -> Result<String, String> {
    may_write(c)?;
    let u = c.owner().ok_or("not_connected")?;
    let copy = Copy {
        format: 1, time: now(), card: c.me, name: u.long_name.clone(), why: why.into(), firmware: c.about.as_ref().map(|a| a.firmware_version.clone()).unwrap_or_default(), user: u.encode_to_vec(),
        config: c.config.values().filter(|x| !matches!(x.payload_variant, Some(C::Security(_)))).map(Message::encode_to_vec).collect(),
        module: c.module.values().map(Message::encode_to_vec).collect(), channels: c.channels.values().map(Message::encode_to_vec).collect(),
    };
    let mut n = 0;
    let file = loop { let f = format!("{}{}.meshz", copy.time, if n == 0 { "".into() } else { format!("-{n}") }); if !folder().join(&f).exists() { break f } n += 1 };
    put(&folder().join(&file), &guard(&serde_json::to_vec(&copy).unwrap(), true)?)?;
    open(&file)?; // it is only a copy when it can be read
    Ok(file)
}
fn open(file: &str) -> Result<Copy, String> {
    if file.is_empty() || !file.trim_end_matches(".meshz").chars().all(|c| c.is_ascii_digit() || c == '-') { return Err("bad_copy".into()) }
    let b = fs::read(folder().join(file)).map_err(|_| "bad_copy")?;
    serde_json::from_slice::<Copy>(&guard(&b, false)?).ok().filter(|c| c.format == 1).ok_or("bad_copy".into())
}
pub fn list() -> Vec<Value> {
    let mut v: Vec<_> = fs::read_dir(folder()).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".meshz"))
        .map(|f| match open(&f) { Ok(c) => json!({"file": f, "time": c.time, "card": c.card, "name": c.name, "why": c.why, "channels": c.channels.iter().filter(|b| pb::Channel::decode(&b[..]).is_ok_and(|c| c.role != 0)).count()}), Err(_) => json!({"file": f, "time": f.split(['-', '.']).next().and_then(|t| t.parse::<u64>().ok()), "bad": true}) }).collect();
    v.sort_by_key(|c| std::cmp::Reverse(c["time"].as_u64()));
    v
}
/// To the Recycle Bin is not possible for a locked copy that must not spread; the window asks first.
pub fn forget(file: &str) -> Result<(), String> {
    if !list().iter().any(|c| c["file"] == file) { return Err("bad_copy".into()) }
    fs::remove_file(folder().join(file)).map_err(|_| "no_write".into())
}
/// Which parts of the card differ from the copy, and what would be written.
pub fn back(c: &Card, file: &str) -> Result<Plan, String> {
    may_write(c)?;
    let k = open(file)?;
    if k.card != c.me { return Err("other_card".into()) }
    let mut p = Plan::default();
    let part = |p: &mut Plan, word: String, a: A| { p.rows.push((word, Value::Null, Value::Null)); p.parts.push(a) };
    let (now, old) = (c.owner().ok_or("not_connected")?, pb::User::decode(&k.user[..]).map_err(|_| "bad_copy")?);
    if (&now.long_name, &now.short_name) != (&old.long_name, &old.short_name) { part(&mut p, "names".into(), A::SetOwner(pb::User { long_name: old.long_name, short_name: old.short_name, ..now.clone() })) }
    for b in &k.config {
        let x = pb::Config::decode(&b[..]).map_err(|_| "bad_copy")?;
        let n = config_kind(&x).ok_or("bad_copy")?;
        if let Some(C::Lora(l)) = &x.payload_variant && (!crate::wire::legal(l.region) || Some(l.region) != c.lora().map(|n| n.region)) { return Err("not_legal".into()) }
        if c.config.get(&n) != Some(&x) { part(&mut p, format!("config{n}"), A::SetConfig(x)) }
    }
    for b in &k.module { let x = pb::ModuleConfig::decode(&b[..]).map_err(|_| "bad_copy")?; let n = module_kind(&x).ok_or("bad_copy")?; if c.module.get(&n) != Some(&x) { part(&mut p, "module".into(), A::SetModuleConfig(x)) } }
    for b in &k.channels { let x = pb::Channel::decode(&b[..]).map_err(|_| "bad_copy")?; if c.channels.get(&x.index) != Some(&x) { part(&mut p, "channels".into(), A::SetChannel(x)) } }
    p.rows.dedup_by(|a, b| a.0 == b.0);
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::Pretend;
    fn card() -> Card { let mut c = Card::new(false); for m in Pretend::new().everything(1) { c.take(&m); } c }
    #[test]
    fn only_what_differs_is_written_and_the_pin_stays_hidden() {
        let c = card();
        let p = plan(&c, &Wish { long: Some(" My tracker ".into()), sound: Some(true), every: Some(1800), pin: Some("482913".into()), ..Default::default() }).unwrap();
        assert_eq!(p.rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["every", "pin"]);
        assert_eq!(p.parts.len(), 2);
        assert!(!json!(p.rows).to_string().contains("482913"));
        // The rest of the part goes back as it was.
        let A::SetConfig(pb::Config { payload_variant: Some(C::Position(x)) }) = &p.parts[0] else { panic!() };
        assert_eq!((x.position_broadcast_secs, x.gps_update_interval, x.position_flags, x.gps_mode), (1800, 120, 811, 1));
    }
    #[test]
    fn bad_wishes_are_refused() {
        let c = card();
        let bad = |w: Wish| plan(&c, &w).err();
        assert_eq!(bad(Wish { long: Some("  ".into()), ..Default::default() }).as_deref(), Some("bad_name"));
        assert_eq!(bad(Wish { short: Some("ΑΒΓ".into()), ..Default::default() }).as_deref(), Some("long_name"));
        for p in ["123456", "12345", "0012345", "000001", "abcdef", "+12345"] { assert_eq!(bad(Wish { pin: Some(p.into()), ..Default::default() }).as_deref(), Some("bad_pin"), "{p}") }
        assert_eq!(bad(Wish { every: Some(30), ..Default::default() }).as_deref(), Some("bad_time"));
        let mut n = card(); n.newer = true;
        assert_eq!(plan(&n, &Wish::default()).err().as_deref(), Some("newer"));
        assert_eq!(plan(&Card::new(false), &Wish::default()).err().as_deref(), Some("not_connected"));
    }
    #[test]
    fn a_copy_is_locked_comes_back_and_keeps_no_private_key() {
        let d = tempfile::tempdir().unwrap();
        let _one = crate::settings::test_home(d.path());
        let mut c = card();
        let f = keep(&c, "test").unwrap();
        let raw = fs::read(folder().join(&f)).unwrap();
        assert!(!raw.windows(10).any(|w| w == b"My tracker"), "readable");
        let k = open(&f).unwrap();
        assert!(!k.config.iter().any(|b| b.windows(32).any(|w| w == [2; 32])), "private key");
        assert!(back(&c, &f).unwrap().parts.is_empty());
        c.nodes.get_mut(&c.me).unwrap().user.as_mut().unwrap().long_name = "Other".into();
        c.channels.get_mut(&1).unwrap().settings.as_mut().unwrap().name = "x".into();
        assert_eq!(back(&c, &f).unwrap().rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["names", "channels"]);
        c.me = 5; c.nodes.insert(5, pb::NodeInfo { num: 5, user: Some(Default::default()), ..Default::default() });
        assert_eq!(back(&c, &f).err().as_deref(), Some("other_card"));
        assert!(open("..\\settings").is_err() && forget("nothing.meshz").is_err());
        assert_eq!(list().len(), 1); forget(&f).unwrap(); assert!(list().is_empty());
        // The card must be complete.
        assert!(keep(&Card::new(false), "x").is_err());
    }
}
