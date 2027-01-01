//! Adding, joining, sharing and deleting channels. Keys are made and read here and never go into a log or a list.
use crate::card::{Card, preset};
use base64::{Engine, engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD}};
use meshtastic::{Message, protobufs::{self as pb, admin_message::PayloadVariant as A}};
use serde::Deserialize;
use serde_json::{Value, json};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, BCryptHash};

#[derive(Clone, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase", deny_unknown_fields)]
pub enum Do {
    /// `own`: a new secret key; otherwise the one that everybody knows.
    Add { name: String, own: bool, exact: u32 },
    Join { link: String },
    /// One that the Greek community (m-powered.gr) offers to everybody.
    Public { name: String },
    Remove { index: i32 },
    Exact { index: i32, exact: u32 },
}
/// Their key is known to all: it stands in the community's own link.
const PUBLIC: [&str; 2] = ["Test", "Bots"];
const PUBLIC_KEY: [u8; 1] = [2];
pub struct Target { pub all: Vec<pb::Channel>, /** tags of the channels that are no longer there */ pub gone: Vec<String>, pub parts: Vec<A>, pub rows: Vec<(String, Value, Value)> }

/// Tells channels apart by name and key, without giving the key away.
pub fn tag(s: &pb::ChannelSettings) -> String {
    let (mut b, mut h) = ([s.name.as_bytes(), &[0], &s.psk].concat(), [0; 32]);
    b.splice(0..0, *b"MeshZ channel ");
    if unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, &b, &mut h) }.is_err() { return String::new() }
    h[..8].iter().map(|b| format!("{b:02x}")).collect()
}
/// Place and tag of every working channel.
pub fn tags(c: &Card) -> Vec<(u32, String)> { c.channels.values().filter(|x| x.role != 0).filter_map(|x| Some((x.index as u32, tag(x.settings.as_ref()?)))).filter(|x| !x.1.is_empty()).collect() }

fn random() -> Result<Vec<u8>, String> { let mut k = vec![0; 32]; unsafe { BCryptGenRandom(None, &mut k, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|_| "no_key_made")?; Ok(k) }
fn good_name(s: &str) -> Result<String, String> {
    let s = s.trim();
    if s.is_empty() || s.chars().any(char::is_control) || s.eq_ignore_ascii_case("admin") { return Err("bad_name".into()) }
    if s.len() > 11 { return Err("long_channel".into()) }
    Ok(s.into())
}
fn exactness(n: u32) -> Result<u32, String> { if n == 0 || n == 32 || (10..=19).contains(&n) { Ok(n) } else { Err("bad_exact".into()) } }
fn exact_of(c: &pb::ChannelSettings, main: bool) -> u32 { c.module_settings.as_ref().map_or(if main { 32 } else { 0 }, |m| m.position_precision) }
/// What makes a channel the same for two cards, and what MeshZ sets.
pub fn same(a: &pb::Channel, b: &pb::Channel) -> bool {
    if a.role == 0 && b.role == 0 { return true }
    let k = |c: &pb::Channel| c.settings.as_ref().map(|s| (s.name.clone(), s.psk.clone(), exact_of(s, c.role == 1), s.uplink_enabled, s.downlink_enabled));
    a.role == b.role && k(a) == k(b)
}
fn main_name(c: &Card) -> String { c.lora().map(|l| if l.use_preset { preset(l.modem_preset) } else { "Custom".into() }).unwrap_or_default() }

/// From "https://meshtastic.org/e/#…"; what stands before the # does not matter.
fn read_link(link: &str) -> Result<pb::ChannelSet, String> {
    let (site, code) = link.trim().split_once('#').ok_or("bad_link")?;
    if !site.to_lowercase().contains("meshtastic.org/e") || code.len() > 2000 { return Err("bad_link".into()) }
    let code = code.split('?').next().unwrap_or("").trim_end_matches('=');
    let set = URL_SAFE_NO_PAD.decode(code).ok().or_else(|| URL_SAFE.decode(code).ok()).and_then(|b| pb::ChannelSet::decode(&b[..]).ok()).ok_or("bad_link")?;
    if set.settings.is_empty() || set.settings.len() > 8 { Err("bad_link".into()) } else { Ok(set) }
}

pub fn target(c: &Card, what: &Do) -> Result<Target, String> {
    if !c.complete { return Err("not_connected".into()) }
    if c.newer { return Err("newer".into()) }
    let main = main_name(c);
    let mut now: Vec<(Option<u32>, pb::ChannelSettings)> = c.channels.values().filter(|x| x.role != 0).filter_map(|x| Some((Some(x.index as u32), x.settings.clone()?))).collect();
    if now.first().is_none_or(|x| x.0 != Some(0)) { return Err("no_part".into()) }
    let mut rows = vec![];
    let named = |i: usize, s: &pb::ChannelSettings| if s.name.is_empty() && i == 0 { main.clone() } else { s.name.clone() };
    let mut add = |now: &mut Vec<(Option<u32>, pb::ChannelSettings)>, name: String, psk: Vec<u8>, exact: u32| -> Result<bool, String> {
        if now.iter().enumerate().any(|(i, (_, s))| named(i, s) == name && s.psk == psk) { return Ok(false) }
        if now.len() >= 8 { return Err("full".into()) }
        rows.push(("add".to_string(), Value::Null, json!(name)));
        // Nothing of it goes to the internet through this card.
        now.push((None, pb::ChannelSettings { name, psk, module_settings: Some(pb::ModuleSettings { position_precision: exact, ..Default::default() }), ..Default::default() }));
        Ok(true)
    };
    let place = |now: &[(Option<u32>, pb::ChannelSettings)], index: i32| now.iter().position(|x| x.0 == u32::try_from(index).ok()).ok_or("no_channel".to_string());
    match what {
        Do::Add { name, own, exact } => { let k = if *own { random()? } else { vec![1] }; if !add(&mut now, good_name(name)?, k, exactness(*exact)?)? { return Err("have_channel".into()) } }
        Do::Public { name } => { let n = PUBLIC.iter().find(|n| *n == name).ok_or("no_channel")?; if !add(&mut now, n.to_string(), PUBLIC_KEY.to_vec(), 0)? { return Err("have_channel".into()) } }
        Do::Join { link } => {
            let set = read_link(link)?;
            // On another speed or band nobody of that group would hear this card.
            if let (Some(l), Some(m)) = (&set.lora_config, c.lora()) && ((l.region != 0 && l.region != m.region) || l.use_preset != m.use_preset || (l.use_preset && l.modem_preset != m.modem_preset) || (!l.use_preset && (l.bandwidth, l.spread_factor, l.coding_rate) != (m.bandwidth, m.spread_factor, m.coding_rate))) { return Err("other_radio".into()) }
            let mut any = false;
            for s in set.settings {
                if !matches!(s.psk.len(), 0 | 1 | 16 | 32) { return Err("bad_link".into()) }
                // Without a name it is the main one of its preset.
                let name = if s.name.is_empty() { main.clone() } else { good_name(&s.name)? };
                any |= add(&mut now, name, s.psk, 0)?;
            }
            if !any { return Err("have_channel".into()) }
        }
        Do::Remove { index } => { let i = place(&now, *index)?; if i == 0 { return Err("main_stays".into()) } let (_, s) = now.remove(i); rows.push(("remove".into(), json!(s.name), Value::Null)); }
        Do::Exact { index, exact } => {
            let i = place(&now, *index)?; let e = exactness(*exact)?; let before = exact_of(&now[i].1, i == 0);
            if before == e { return Err("nothing".into()) }
            let mut m = now[i].1.module_settings.unwrap_or_default(); m.position_precision = e; now[i].1.module_settings = Some(m);
            rows.push(("exact".into(), json!(before), json!(e)));
        }
    }
    // Working channels must follow each other without a gap.
    let stay: Vec<_> = now.iter().map(|(_, s)| tag(s)).collect();
    let gone = tags(c).into_iter().map(|x| x.1).filter(|t| !stay.contains(t)).collect();
    let all: Vec<_> = (0..8).map(|i| match now.get(i) { Some((_, s)) => pb::Channel { index: i as i32, role: if i == 0 { 1 } else { 2 }, settings: Some(s.clone()) }, None => pb::Channel { index: i as i32, role: 0, settings: Some(Default::default()) } }).collect();
    let none = pb::Channel::default();
    let parts = all.iter().filter(|n| !same(n, c.channels.get(&n.index).unwrap_or(&none))).cloned().map(A::SetChannel).collect();
    Ok(Target { all, gone, parts, rows })
}
pub fn reached(c: &Card, all: &[pb::Channel]) -> bool { let none = pb::Channel::default(); all.iter().all(|n| same(n, c.channels.get(&n.index).unwrap_or(&none))) }

/// The link holds the key: whoever sees it can read the channel.
pub fn link(c: &Card, index: i32) -> Result<String, String> {
    let x = c.channels.get(&index).filter(|x| x.role != 0).ok_or("no_channel")?;
    let mut s = x.settings.clone().ok_or("no_channel")?;
    if s.name.is_empty() { s.name = main_name(c) }
    s.module_settings = Some(Default::default());
    (s.uplink_enabled, s.downlink_enabled) = (false, false);
    let set = pb::ChannelSet { settings: vec![s], lora_config: c.lora().cloned() };
    Ok(format!("https://meshtastic.org/e/?add=true#{}", URL_SAFE_NO_PAD.encode(set.encode_to_vec())))
}
/// The squares of the code, row by row.
pub fn qr(link: &str) -> Result<Value, String> {
    let q = qrcodegen::QrCode::encode_text(link, qrcodegen::QrCodeEcc::Medium).map_err(|_| "too_long")?;
    let n = q.size();
    Ok(json!({"size": n, "dark": (0..n).flat_map(|y| (0..n).map(move |x| (x, y))).map(|(x, y)| if q.get_module(x, y) { '1' } else { '0' }).collect::<String>()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::Pretend;
    fn card() -> Card { let mut c = Card::new(false); for m in Pretend::new().everything(1) { c.take(&m); } c }
    /// As the Greek community's page m-powered.gr gives it: LongFast, Test and Bots, all with the known key.
    const GREEK: &str = "https://meshtastic.org/e/#ChMSAQEaCExvbmdGYXN0KAE6AggOCgsSAQIaBFRlc3QoAQoLEgECGgRCb3RzKAESEAgBOANABEgBaAHABgHIBgE";
    #[test]
    fn a_real_link_adds_only_what_is_new_and_tells_no_place() {
        let t = target(&card(), &Do::Join { link: GREEK.into() }).unwrap();
        assert_eq!(t.rows.iter().map(|r| r.2.as_str().unwrap()).collect::<Vec<_>>(), ["Test", "Bots"]);
        for (i, n) in [(2, "Test"), (3, "Bots")] { let s = t.all[i].settings.as_ref().unwrap(); assert_eq!((s.name.as_str(), s.psk.len(), s.uplink_enabled, exact_of(s, false)), (n, 1, false, 0)); }
        assert_eq!(t.parts.len(), 2);
        for (i, n) in PUBLIC.iter().enumerate() { let p = target(&card(), &Do::Public { name: n.to_string() }).unwrap(); let (a, b) = (p.all[2].settings.clone().unwrap(), t.all[2 + i].settings.clone().unwrap()); assert_eq!((a.name, a.psk), (b.name, b.psk)); }
        assert!(target(&card(), &Do::Public { name: "Other".into() }).is_err());
    }
    #[test]
    fn share_and_join_fit_together() {
        let mut c = card();
        let l = link(&c, 1).unwrap();
        assert_eq!(target(&c, &Do::Join { link: l.clone() }).err().as_deref(), Some("have_channel"));
        let key = c.channels.remove(&1).unwrap().settings.unwrap().psk;
        let t = target(&c, &Do::Join { link: l.clone() }).unwrap();
        assert_eq!(t.all[1].settings.as_ref().unwrap().psk, key);
        let q = qr(&l).unwrap(); let n = q["size"].as_u64().unwrap(); assert_eq!(q["dark"].as_str().unwrap().len() as u64, n * n);
        // Another speed.
        let set = pb::ChannelSet { settings: vec![pb::ChannelSettings { name: "x".into(), ..Default::default() }], lora_config: Some(pb::config::LoRaConfig { use_preset: true, modem_preset: 4, region: 3, ..Default::default() }) };
        assert_eq!(target(&c, &Do::Join { link: format!("https://meshtastic.org/e/#{}", URL_SAFE_NO_PAD.encode(set.encode_to_vec())) }).err().as_deref(), Some("other_radio"));
        for bad in ["", "https://example.com/#AAAA", "https://meshtastic.org/e/#", "https://meshtastic.org/e/#%%%"] { assert_eq!(target(&c, &Do::Join { link: bad.into() }).err().as_deref(), Some("bad_link"), "{bad}") }
    }
    #[test]
    fn adding_removing_and_moving_up() {
        let mut c = card();
        let add = |c: &Card, n: &str, own| target(c, &Do::Add { name: n.into(), own, exact: 0 });
        let (a, b) = (add(&c, "Οικογ", true).unwrap(), add(&c, "Οικογ", true).unwrap());
        let key = |t: &Target| t.all[2].settings.as_ref().unwrap().psk.clone();
        assert!(key(&a).len() == 32 && key(&a) != key(&b));
        for (n, e) in [("", "bad_name"), ("Admin", "bad_name"), ("Οικογένεια", "long_channel")] { assert_eq!(add(&c, n, true).err().as_deref(), Some(e)) }
        for x in a.all { c.channels.insert(x.index, x); }
        let t = target(&c, &Do::Remove { index: 1 }).unwrap();
        assert_eq!(t.gone, [tags(&c)[1].1.clone()]);
        assert_eq!(t.all[1].settings.as_ref().unwrap().name, "Οικογ"); assert_eq!(t.all[2].role, 0); assert_eq!(t.parts.len(), 2);
        assert_eq!(target(&c, &Do::Remove { index: 0 }).err().as_deref(), Some("main_stays"));
        assert_eq!(target(&c, &Do::Exact { index: 0, exact: 13 }).err().as_deref(), Some("nothing"));
        assert_eq!(target(&c, &Do::Exact { index: 0, exact: 0 }).unwrap().parts.len(), 1);
        for i in 3..8 { c.channels.insert(i, pb::Channel { index: i, role: 2, settings: Some(pb::ChannelSettings { name: format!("n{i}"), psk: vec![1], ..Default::default() }) }); }
        assert_eq!(add(&c, "nine", false).err().as_deref(), Some("full"));
    }
}
