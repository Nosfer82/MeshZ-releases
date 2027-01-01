//! What is known about the card and the nodes it hears.
use crate::{book::{Book, Note}, diary::Diary};
use serde::Serialize;
use meshtastic::{Message, protobufs::{self as pb, config::PayloadVariant as C, from_radio::PayloadVariant as F, mesh_packet::PayloadVariant as P, module_config::PayloadVariant as M, telemetry::Variant as V}};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, BTreeSet}, time::{SystemTime, UNIX_EPOCH}};

pub const FACTORY_PIN: u32 = 123456;
pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

#[derive(Default)]
pub struct Card {
    pub me: u32,
    pub about: Option<pb::DeviceMetadata>,
    pub nodes: BTreeMap<u32, pb::NodeInfo>,
    pub channels: BTreeMap<i32, pb::Channel>,
    pub config: BTreeMap<u8, pb::Config>,
    pub module: BTreeMap<u8, pb::ModuleConfig>,
    pub air: Option<(u64, pb::EnvironmentMetrics)>,
    /// Everything arrived that the card tells at the start.
    pub complete: bool,
    /// A part of the settings has something this program does not know: nothing may be written then.
    pub newer: bool,
    /// When the card last said anything.
    pub heard: u64,
    pub book: Book,
    /// The newest last.
    pub asks: Vec<Ask>,
    pub diary: Diary,
    /// Heard for the first time, but the name is not known yet.
    strangers: BTreeSet<u32>,
    /// Names to tell the person about.
    pub met: Vec<String>,
    /// The pretend card keeps nothing on the disk.
    pub keep: bool,
}
/// A question to the mesh and what came back.
#[derive(Clone, Default, Serialize, Debug)]
pub struct Ask {
    pub id: u32,
    /// "ping" (who hears me), "range" (the same, for the range test), "way" or "place"
    pub kind: &'static str,
    pub to: u32,
    pub time: u64,
    pub done: bool,
    /// A problem of its own, such as "a_no_way".
    pub error: Option<&'static str>,
    pub answers: Vec<Value>,
    /// Where the card was, for the range test.
    #[serde(skip)]
    pub at: Option<(i32, i32)>,
}
impl Ask { pub fn patience(&self) -> u64 { if matches!(self.kind, "ping" | "range") { 30 } else { 60 } } }

/// What changed, so that the window draws only when it must.
#[derive(Default, Debug, PartialEq, Clone, Copy)]
pub struct News { pub card: bool, pub talk: bool, pub fresh: bool, pub complete: bool, pub asks: bool }

pub fn config_kind(c: &pb::Config) -> Option<u8> {
    Some(match c.payload_variant.as_ref()? { C::Device(_) => 1, C::Position(_) => 2, C::Power(_) => 3, C::Network(_) => 4, C::Display(_) => 5, C::Lora(_) => 6, C::Bluetooth(_) => 7, C::Security(_) => 8, _ => return None })
}
/// The number of the part in the message itself; each kind has its own.
pub fn module_kind(m: &pb::ModuleConfig) -> Option<u8> { m.payload_variant.as_ref()?; m.encode_to_vec().first().map(|_| { let b = m.encode_to_vec(); prost::encoding::decode_key(&mut &b[..]).map_or(0, |k| k.0 as u8) }) }

impl Card {
    pub fn new(keep: bool) -> Self { Self { keep, ..Default::default() } }
    /// Before reading everything again. Messages stay.
    pub fn begin(&mut self) {
        let (book, asks, diary) = (std::mem::take(&mut self.book), std::mem::take(&mut self.asks), std::mem::take(&mut self.diary));
        *self = Self { book, asks, diary, keep: self.keep, ..Default::default() };
    }
    pub fn take(&mut self, raw: &[u8]) -> News {
        let mut news = News::default();
        let Ok(f) = pb::FromRadio::decode(raw) else { return news };
        self.heard = now();
        let Some(v) = f.payload_variant.clone() else { return news };
        news.card = true;
        match v {
            F::MyInfo(i) => {
                if self.book.me != i.my_node_num { self.book = Book::open(i.my_node_num, self.keep); self.diary = Diary::open(i.my_node_num, self.keep); news.talk = true; }
                self.me = i.my_node_num;
            }
            F::Metadata(m) => self.about = Some(m),
            F::NodeInfo(n) => { if n.num == self.me && let Some(p) = &n.position { self.diary.place(p) } self.nodes.insert(n.num, n); }
            F::Channel(c) => { self.same(&f, raw); self.channels.insert(c.index, c); }
            F::Config(c) => if let Some(k) = config_kind(&c) { self.same(&f, raw); self.config.insert(k, c); },
            F::ModuleConfig(m) => if let Some(k) = module_kind(&m) { self.same(&f, raw); self.module.insert(k, m); } else { self.newer = true },
            F::ConfigCompleteId(_) => { self.complete = true; news.complete = true; let t = crate::channels::tags(self); news.talk |= self.book.settle(&t); }
            F::Packet(p) => self.packet(p, &mut news),
            _ => news.card = false,
        }
        news
    }
    fn same(&mut self, f: &pb::FromRadio, raw: &[u8]) { if f.encoded_len() != raw.len() { self.newer = true } }

    fn packet(&mut self, p: pb::MeshPacket, news: &mut News) {
        let from = if p.from == 0 { self.me } else { p.from };
        let time = if p.rx_time > 1_600_000_000 { p.rx_time as u64 } else { now() };
        if self.complete && from != self.me && !self.nodes.contains_key(&from) { self.strangers.insert(from); }
        let n = self.nodes.entry(from).or_insert_with(|| pb::NodeInfo { num: from, ..Default::default() });
        n.last_heard = n.last_heard.max(time as u32);
        if from != self.me {
            if p.rx_snr != 0.0 { n.snr = p.rx_snr }
            if p.hop_start >= p.hop_limit && p.hop_start > 0 { n.hops_away = Some(p.hop_start - p.hop_limit) }
            n.via_mqtt = p.via_mqtt;
            if n.hops_away == Some(0) && !p.via_mqtt && p.rx_snr != 0.0 { self.diary.signal(time, from, p.rx_snr) }
        }
        let Some(P::Decoded(d)) = p.payload_variant else { return };
        let body = &d.payload[..];
        match pb::PortNum::try_from(d.portnum) {
            Ok(pb::PortNum::NodeinfoApp) => if let Ok(u) = pb::User::decode(body) { if self.strangers.remove(&from) { self.met.push(u.long_name.clone()) } n.user = Some(u) },
            Ok(pb::PortNum::PositionApp) => if let Ok(x) = pb::Position::decode(body) && x.latitude_i.is_some() {
                // What the card sends out about itself is rougher than what it knows.
                if from != self.me || n.position.as_ref().is_none_or(|old| about(old).is_some() || place(n).is_none()) || about(&x).is_none() { n.position = Some(x) }
                if d.request_id != 0 && let Some(a) = self.asks.iter_mut().find(|a| a.id == d.request_id && a.kind == "place" && !a.done) { a.answers.push(json!({"num": from, "bits": x.precision_bits})); a.done = true; news.asks = true; }
            },
            Ok(pb::PortNum::TelemetryApp) => match pb::Telemetry::decode(body).ok().and_then(|t| t.variant) {
                Some(V::DeviceMetrics(m)) => { if from == self.me { self.diary.power(time, &m) } n.device_metrics = Some(m) }
                Some(V::EnvironmentMetrics(e)) if from == self.me => { self.diary.air(time, &e); self.air = Some((time, e)) }
                _ => {}
            },
            Ok(pb::PortNum::TextMessageApp) => {
                let mine = from == self.me;
                let text = String::from_utf8_lossy(body).into_owned();
                let of = self.tag(p.to, p.channel);
                if self.book.add(Note { id: p.id, from, to: p.to, channel: p.channel, of, text, time, mine, seen: mine, state: if mine { "sent".into() } else { "".into() } }) { news.talk = true; news.fresh = !mine; }
            }
            Ok(pb::PortNum::RoutingApp) => if let Ok(r) = pb::Routing::decode(body) && let Some(pb::routing::Variant::ErrorReason(e)) = r.variant {
                news.talk |= self.book.answer(d.request_id, from, e);
                if e != 0 && let Some(a) = self.asks.iter_mut().find(|a| a.id == d.request_id && !a.done) { a.done = true; a.error = Some(match e { 9 => "a_no_time", 8 => "a_refused", _ => "a_no_way" }); news.asks = true; }
            },
            Ok(pb::PortNum::TracerouteApp) => if let Ok(r) = pb::RouteDiscovery::decode(body) && let Some(a) = self.asks.iter_mut().find(|a| a.id == d.request_id && d.request_id != 0 && !a.done) {
                if matches!(a.kind, "ping" | "range") {
                    if from != self.me && !a.answers.iter().any(|x| x["num"] == from) { a.answers.push(json!({"num": from, "there": r.snr_towards.first().and_then(|s| db(*s)), "back": if p.hop_start == p.hop_limit { Some(p.rx_snr) } else { None }})); news.asks = true; }
                } else if from == a.to { a.answers.push(ways(self.me, from, &r, p.rx_snr)); a.done = true; news.asks = true; }
            },
            _ => {}
        }
    }

    /// For a message: which channel it belongs to, when it is for everyone there.
    pub fn tag(&self, to: u32, channel: u32) -> String { self.channels.get(&(channel as i32)).filter(|c| to == u32::MAX && c.role != 0).and_then(|c| c.settings.as_ref()).map(crate::channels::tag).unwrap_or_default() }
    pub fn lora(&self) -> Option<&pb::config::LoRaConfig> { match self.config.get(&6)?.payload_variant.as_ref()? { C::Lora(l) => Some(l), _ => None } }
    pub fn position(&self) -> Option<&pb::config::PositionConfig> { match self.config.get(&2)?.payload_variant.as_ref()? { C::Position(l) => Some(l), _ => None } }
    pub fn bluetooth(&self) -> Option<&pb::config::BluetoothConfig> { match self.config.get(&7)?.payload_variant.as_ref()? { C::Bluetooth(l) => Some(l), _ => None } }
    pub fn alerts(&self) -> Option<&pb::module_config::ExternalNotificationConfig> { self.module.values().find_map(|m| match m.payload_variant.as_ref()? { M::ExternalNotification(x) => Some(x), _ => None }) }
    pub fn telemetry(&self) -> Option<&pb::module_config::TelemetryConfig> { self.module.values().find_map(|m| match m.payload_variant.as_ref()? { M::Telemetry(x) => Some(x), _ => None }) }
    pub fn owner(&self) -> Option<&pb::User> { self.nodes.get(&self.me)?.user.as_ref() }
    pub fn hops(&self) -> u32 { self.lora().map_or(3, |l| l.hop_limit).clamp(1, 7) }
    pub fn legal(&self) -> bool { self.lora().is_some_and(|l| crate::wire::legal(l.region)) }

    /// For the list of devices.
    pub fn brief(&self) -> Value {
        json!({"name": self.owner().map_or(format!("!{:08x}", self.me), |u| u.long_name.clone()), "model": self.about.as_ref().map(|a| model(a.hw_model)), "tracker": self.about.as_ref().is_some_and(|a| a.hw_model == pb::HardwareModel::TrackerT1000E as i32),
            "battery": self.nodes.get(&self.me).and_then(|n| n.device_metrics.as_ref()).and_then(|m| m.battery_level)})
    }
    /// For the window. No key, no PIN.
    pub fn view(&self) -> Value {
        let own = self.nodes.get(&self.me);
        let m = own.and_then(|n| n.device_metrics.as_ref());
        let at = own.and_then(place);
        let preset = self.lora().map(|l| if l.use_preset { preset(l.modem_preset) } else { "Custom".into() }).unwrap_or_default();
        let mut nodes: Vec<_> = self.nodes.values().filter(|n| n.num != self.me).map(|n| {
            let p = place(n);
            json!({"num": n.num, "name": n.user.as_ref().map(|u| &u.long_name), "short": n.user.as_ref().map(|u| &u.short_name), "id": format!("!{:08x}", n.num),
                "model": n.user.as_ref().filter(|u| u.hw_model != 0).map(|u| model(u.hw_model)),
                "heard": n.last_heard, "hops": n.hops_away, "snr": n.snr, "mqtt": n.via_mqtt, "battery": n.device_metrics.as_ref().and_then(|m| m.battery_level),
                "lat": p.map(|p| p.0), "lon": p.map(|p| p.1), "off": p.and(n.position.as_ref()).and_then(about), "km": at.zip(p).map(|(a, b)| km(a, b))})
        }).collect();
        nodes.sort_by_key(|n| std::cmp::Reverse(n["heard"].as_u64()));
        let channels: Vec<_> = self.channels.values().filter(|c| c.role != 0).filter_map(|c| {
            let s = c.settings.as_ref()?;
            let exact = s.module_settings.as_ref().map_or(if c.role == 1 { 32 } else { 0 }, |m| m.position_precision);
            Some(json!({"index": c.index, "main": c.role == 1, "name": if s.name.is_empty() { &preset } else { &s.name }, "lock": match s.psk.len() { 0 => "open", 1 => "public", _ => "own" }, "exact": exact, "mqtt": s.uplink_enabled || s.downlink_enabled}))
        }).collect();
        json!({
            "num": self.me, "id": format!("!{:08x}", self.me), "name": self.owner().map(|u| &u.long_name), "short": self.owner().map(|u| &u.short_name),
            "model": self.about.as_ref().map(|a| model(a.hw_model)), "tracker": self.about.as_ref().is_some_and(|a| a.hw_model == pb::HardwareModel::TrackerT1000E as i32), "bluetooth": self.about.as_ref().is_some_and(|a| a.has_bluetooth),
            "firmware": self.about.as_ref().map(|a| a.firmware_version.split('.').take(3).collect::<Vec<_>>().join(".")),
            "region": self.lora().and_then(|l| pb::config::lo_ra_config::RegionCode::try_from(l.region).ok().map(|r| r.as_str_name().to_string()).or(crate::wire::region_name(l.region))), "legal": self.legal(), "preset": preset, "hops": self.hops(),
            "battery": m.and_then(|m| m.battery_level), "volt": m.and_then(|m| m.voltage), "channel_use": m.and_then(|m| m.channel_utilization), "air_use": m.and_then(|m| m.air_util_tx),
            "warm": self.air.as_ref().and_then(|a| a.1.temperature), "light": self.air.as_ref().and_then(|a| a.1.lux), "air_time": self.air.as_ref().map(|a| a.0),
            /* the list of nodes leaves this number out; then it is 0 and means nothing */ "sats": own.and_then(|n| n.position.as_ref()).map(|p| p.sats_in_view).filter(|n| *n > 0), "lat": at.map(|p| p.0), "lon": at.map(|p| p.1), "off": at.and(own).and_then(|n| n.position.as_ref()).and_then(about), "at_time": own.and_then(|n| n.position.as_ref()).map(|p| p.time),
            "nodes": nodes, "channels": channels, "complete": self.complete, "newer": self.newer, "heard": self.heard,
            "settings": self.settings(),
        })
    }
    /// The settings MeshZ can change, as they are now. Of the PIN only whether it is still the factory's.
    pub fn settings(&self) -> Value {
        use pb::config::bluetooth_config::PairingMode;
        json!({
            "long": self.owner().map(|u| &u.long_name), "short": self.owner().map(|u| &u.short_name),
            "sound": self.alerts().map(|a| a.enabled && a.alert_message_buzzer),
            "every": self.position().map(|p| p.position_broadcast_secs),
            "sensors": self.telemetry().map(|t| t.environment_measurement_enabled),
            "pin": self.bluetooth().map(|b| match PairingMode::try_from(b.mode) { Ok(PairingMode::FixedPin) if b.fixed_pin == FACTORY_PIN => "factory", Ok(PairingMode::FixedPin) => "own", Ok(PairingMode::NoPin) => "none", _ => "random" }),
        })
    }
}
/// The mesh counts signal in quarters; -128 means that nobody measured it.
fn db(s: i32) -> Option<f32> { (s != -128).then_some(s as f32 / 4.0) }
/// There and back, as a chain: each node with the signal at which it heard the one before.
fn ways(me: u32, to: u32, r: &pb::RouteDiscovery, last: f32) -> Value {
    let chain = |from: u32, by: &[u32], end: u32, snr: &[i32], last: Option<f32>| {
        let mut v = vec![json!({"num": from})];
        for (i, n) in by.iter().chain(std::iter::once(&end)).enumerate() { v.push(json!({"num": if *n == u32::MAX { None } else { Some(*n) }, "snr": snr.get(i).map_or(if i == by.len() { last } else { None }, |s| db(*s))})); }
        v
    };
    json!({"there": chain(me, &r.route, to, &r.snr_towards, None), "back": chain(to, &r.route_back, me, &r.snr_back, Some(last))})
}
/// The names that Meshtastic itself gives (api.meshtastic.org, 2026-12-25).
pub fn model(n: i32) -> String {
    const NAMES: &str = include_str!("models.txt");
    NAMES.lines().filter_map(|l| l.split_once('\t')).find(|x| x.0.parse() == Ok(n)).map(|x| x.1.to_string()).or_else(|| pb::HardwareModel::try_from(n).ok().map(|h| h.as_str_name().replace('_', " "))).unwrap_or_else(|| format!("#{n}"))
}
pub fn preset(n: i32) -> String {
    use pb::config::lo_ra_config::ModemPreset;
    if let Some(x) = [(10, "LiteFast"), (11, "LiteSlow"), (12, "NarrowFast"), (13, "NarrowSlow")].iter().find(|x| x.0 == n) { return x.1.into() }
    ModemPreset::try_from(n).map(|p| p.as_str_name().split('_').map(|w| w[..1].to_string() + &w[1..].to_lowercase()).collect()).unwrap_or_default()
}
/// How far off a place may be, in metres, when it was made rough on purpose; none for an exact one.
/// The firmware puts it in the middle of a square, so the last bits are a single 1 and then zeros, the same in both numbers.
/// That shows also when the card does not tell the exactness, as in its list of nodes.
pub fn about(p: &pb::Position) -> Option<u32> {
    let (a, b) = (p.latitude_i.unwrap_or(0), p.longitude_i.unwrap_or(0));
    let bits = if (1..32).contains(&p.precision_bits) { p.precision_bits } else if a != 0 && a.trailing_zeros() == b.trailing_zeros() && (10..=30).contains(&a.trailing_zeros()) { 31 - a.trailing_zeros() } else { return None };
    Some((23_905_787.0 / 2f64.powi(bits as i32)).round() as u32)
}
/// Nobody is at 0,0: there the card only says that it does not know.
fn place(n: &pb::NodeInfo) -> Option<(f64, f64)> {
    let p = n.position.as_ref()?;
    let (a, b) = (p.latitude_i? as f64 * 1e-7, p.longitude_i.unwrap_or(0) as f64 * 1e-7);
    ((a != 0.0 || b != 0.0) && a.abs() <= 90.0 && b.abs() <= 180.0).then_some((a, b))
}
pub fn km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (p, q) = (a.0.to_radians(), b.0.to_radians());
    let s = ((q - p) / 2.0).sin().powi(2) + p.cos() * q.cos() * ((b.1 - a.1).to_radians() / 2.0).sin().powi(2);
    12742.0 * s.sqrt().min(1.0).asin()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
    #[test]
    fn reads_a_whole_card_and_tells_no_secrets() {
        let mut c = Card::new(false);
        for m in demo::Pretend::new().everything(3) { c.take(&m); }
        let v = c.view();
        assert!(c.complete && !c.newer);
        assert_eq!((v["model"].as_str(), v["region"].as_str(), v["preset"].as_str(), v["legal"].as_bool()), (Some("Seeed Card Tracker T1000-E"), Some("EU_868"), Some("LongFast"), Some(true)));
        assert_eq!(v["nodes"].as_array().unwrap().len(), 4);
        assert_eq!(v["settings"]["pin"], "factory");
        let text = v.to_string();
        for no in ["psk", "private", "public_key", "123456", "fixed_pin"] { assert!(!text.contains(no), "{no}") }
    }
    #[test]
    fn something_unknown_in_the_settings_is_noticed() {
        let mut c = Card::new(false);
        let mut raw = vec![];
        for m in demo::Pretend::new().everything(3) { if let Some(F::Config(_)) = pb::FromRadio::decode(&m[..]).unwrap().payload_variant { raw = m; break } }
        c.take(&raw); assert!(!c.newer);
        // A new field, number 1000, inside the part and the lengths around it made right.
        let f = pb::FromRadio::decode(&raw[..]).unwrap();
        let Some(F::Config(cfg)) = f.payload_variant else { panic!() };
        let mut inner = cfg.encode_to_vec(); inner.extend([0xC0, 0x3E, 1]);
        let mut out = vec![0x2A]; prost::encoding::encode_varint(inner.len() as u64, &mut out); out.extend(inner);
        c.take(&out); assert!(c.newer);
    }
    #[test]
    fn a_way_is_a_chain_with_unknown_places() {
        let r = pb::RouteDiscovery { route: vec![7, u32::MAX], snr_towards: vec![24, -128, -10], route_back: vec![7], snr_back: vec![8] };
        let v = ways(1, 9, &r, 3.5);
        assert_eq!(v["there"], json!([{"num": 1}, {"num": 7, "snr": 6.0}, {"num": null, "snr": null}, {"num": 9, "snr": -2.5}]));
        assert_eq!(v["back"], json!([{"num": 9}, {"num": 7, "snr": 2.0}, {"num": 1, "snr": 3.5}]));
    }
    #[test]
    fn the_own_place_stays_exact_and_strangers_are_met_once() {
        let mut c = Card::new(false);
        for m in demo::Pretend::new().everything(3) { c.take(&m); }
        let before = c.view()["lat"].clone();
        let rough = pb::Position { latitude_i: Some(1), longitude_i: Some(1), precision_bits: 13, ..Default::default() }.encode_to_vec();
        let send = |c: &mut Card, from, port, b: Vec<u8>| c.take(&demo::packet(from, u32::MAX, port, b, 0));
        send(&mut c, demo::ME, pb::PortNum::PositionApp, rough);
        assert_eq!(c.view()["lat"], before);
        let who = pb::User { long_name: "New".into(), ..Default::default() }.encode_to_vec();
        send(&mut c, 99, pb::PortNum::NodeinfoApp, who.clone()); send(&mut c, 99, pb::PortNum::NodeinfoApp, who.clone()); send(&mut c, 11, pb::PortNum::NodeinfoApp, who);
        assert_eq!(c.met, ["New"]);
    }
    #[test]
    fn distance() { assert!((km((35.0, 25.0), (36.0, 25.0)) - 111.2).abs() < 0.2); assert_eq!(km((1.0, 1.0), (1.0, 1.0)), 0.0) }
    #[test]
    fn rough_places_are_known_by_their_numbers() {
        let p = |a: i32, o: i32, precision_bits| pb::Position { latitude_i: Some(a), longitude_i: Some(o), precision_bits, ..Default::default() };
        // As the firmware makes them.
        let f = |x: i32, n: u32| ((x as u32 & (u32::MAX << (32 - n))) as i32) + (1 << (31 - n));
        for (n, m) in [(10, 23345), (13, 2918), (16, 365), (19, 46)] { for (a, o) in [(340_123_457, 249_876_543), (-338_111_111, 1_512_222_223)] { assert_eq!(about(&p(f(a, n), f(o, n), 0)), Some(m)); assert_eq!(about(&p(f(a, n), f(o, n), n)), Some(m)); } }
        for (a, o) in [(340_123_457, 249_876_543), (340_000_000, 249_000_000), (0, 0), (350_123_456, 250_123_457)] { assert_eq!(about(&p(a, o, 0)), None); assert_eq!(about(&p(a, o, 32)), None); }
    }
    #[test]
    fn a_rough_own_place_gives_way_to_an_exact_one_only() {
        let mut c = Card::new(false);
        for m in demo::Pretend::number(2).everything(3) { c.take(&m); }
        assert_eq!(c.view()["off"], 2918);
        let send = |c: &mut Card, a, bits| { let me = c.me; c.take(&demo::packet(me, u32::MAX, pb::PortNum::PositionApp, pb::Position { latitude_i: Some(a), longitude_i: Some(249_876_543), precision_bits: bits, ..Default::default() }.encode_to_vec(), 0)); c.view() };
        let v = send(&mut c, 340_123_457, 32); assert!(v["off"].is_null() && v["lat"].as_f64().unwrap() > 34.012);
        assert!(send(&mut c, 341_000_000, 13)["off"].is_null(), "the rough one does not come back");
    }
    #[test]
    fn every_model_has_a_name() { assert_eq!(model(43), "Heltec V3"); assert_eq!(model(9999), "#9999"); assert!((1..=127).all(|n| !model(n).is_empty())) }
    #[test]
    fn garbage_is_harmless() { let mut c = Card::new(false); for b in [&[][..], &[0xFF; 30], &[0x0A, 0x05, 1]] { c.take(b); } assert!(!c.complete) }
}
