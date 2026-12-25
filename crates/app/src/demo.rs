//! A pretend card, for tests and for pictures: it answers like the real one and nothing leaves the PC.
use crate::{link::Line, wire::{EVERYONE, Packed}};
use meshtastic::{Message, protobufs::{self as pb, admin_message::PayloadVariant as A, config::{self as cf, PayloadVariant as C}, from_radio::PayloadVariant as F, mesh_packet::PayloadVariant as P, module_config::{self as mc, PayloadVariant as M}, to_radio::PayloadVariant as T}};
use std::{collections::VecDeque, sync::{Arc, Mutex}, time::Duration};

pub const ME: u32 = 0x0D00_0001;
/// What the card remembers, also over a restart.
pub struct Memory { pub user: pb::User, pub config: Vec<pb::Config>, pub module: Vec<pb::ModuleConfig>, pub channels: Vec<pb::Channel>, pub commits: u32, pub texts: Vec<pb::MeshPacket> }
#[derive(Clone)]
pub struct Pretend { pub m: Arc<Mutex<Memory>>, out: VecDeque<Vec<u8>>, gone: bool }

fn user(id: u32, long: &str, short: &str) -> pb::User { pb::User { id: format!("!{id:08x}"), long_name: long.into(), short_name: short.into(), hw_model: pb::HardwareModel::TrackerT1000E as i32, ..Default::default() } }
fn from(v: F) -> Vec<u8> { pb::FromRadio { id: 0, payload_variant: Some(v) }.encode_to_vec() }
pub fn packet(from_: u32, to: u32, port: pb::PortNum, payload: Vec<u8>, request_id: u32) -> Vec<u8> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);
    from(F::Packet(pb::MeshPacket { from: from_, to, id: N.fetch_add(1, std::sync::atomic::Ordering::Relaxed), rx_time: crate::card::now() as u32, rx_snr: 6.0, hop_start: 3, hop_limit: 2, payload_variant: Some(P::Decoded(pb::Data { portnum: port as i32, payload, request_id, ..Default::default() })), ..Default::default() }))
}
fn direct(raw: Vec<u8>) -> Vec<u8> { let mut r = pb::FromRadio::decode(&raw[..]).unwrap(); if let Some(F::Packet(p)) = &mut r.payload_variant { p.hop_limit = p.hop_start } r.encode_to_vec() }
/// In the open sea south of Crete, where nobody lives.
const AT: (i32, i32) = (340_000_000, 249_000_000);
const OTHERS: [(u32, &str, &str, i32, i32, u32, u32); 4] = [(11, "Anna", "ANNA", 90_000, -260_000, 2, 20), (12, "Hill base", "BASE", 420_000, 150_000, 0, 240), (13, "Nikos", "NIK", -150_000, 520_000, 1, 700), (14, "Βάρκα", "BOAT", -560_000, -130_000, 1, 3500)];

impl Pretend {
    #[cfg(test)]
    pub fn new() -> Self { Self::number(1) }
    /// Several pretend devices: the second one is a board with Wi-Fi.
    pub fn number(n: u32) -> Self {
        let config = [
            C::Device(cf::DeviceConfig { node_info_broadcast_secs: 10800, buzzer_gpio: 25, ..Default::default() }), C::Position(cf::PositionConfig { position_broadcast_secs: 900, position_broadcast_smart_enabled: true, gps_update_interval: 120, position_flags: 811, gps_mode: 1, ..Default::default() }),
            C::Power(Default::default()), C::Network(Default::default()), C::Display(Default::default()), C::Lora(cf::LoRaConfig { use_preset: true, region: 3, hop_limit: 3, tx_enabled: true, ..Default::default() }),
            C::Bluetooth(cf::BluetoothConfig { enabled: true, mode: 1, fixed_pin: 123456 }), C::Security(cf::SecurityConfig { public_key: vec![1; 32], private_key: vec![2; 32], serial_enabled: true, ..Default::default() }),
        ].map(|c| pb::Config { payload_variant: Some(c) }).to_vec();
        let module = [M::Mqtt(Default::default()), M::Serial(Default::default()), M::ExternalNotification(mc::ExternalNotificationConfig { enabled: true, alert_message_buzzer: true, use_pwm: true, nag_timeout: 60, ..Default::default() }), M::Telemetry(mc::TelemetryConfig { environment_measurement_enabled: true, ..Default::default() })]
            .map(|c| pb::ModuleConfig { payload_variant: Some(c) }).to_vec();
        let ch = |index, role, name: &str, psk, position_precision| pb::Channel { index, role, settings: Some(pb::ChannelSettings { name: name.into(), psk, module_settings: Some(pb::ModuleSettings { position_precision, ..Default::default() }), ..Default::default() }) };
        let channels = vec![ch(0, 1, "", vec![1], 13), ch(1, 2, "Φίλοι", vec![9; 32], 32), ch(2, 0, "", vec![], 0)];
        Self { m: Arc::new(Mutex::new(Memory { user: if n == 1 { user(ME, "My tracker", "MY") } else { pb::User { hw_model: 43, ..user(ME + n - 1, "Home base", "HOME") } }, config, module, channels, commits: 0, texts: vec![] })), out: VecDeque::new(), gone: false }
    }
    /// The same card after a restart or a new connection.
    pub fn again(&self) -> Self { Self { m: self.m.clone(), out: VecDeque::new(), gone: false } }
    fn me(&self) -> u32 { u32::from_str_radix(self.m.lock().unwrap().user.id.trim_start_matches('!'), 16).unwrap() }
    pub fn everything(&self, id: u32) -> Vec<Vec<u8>> {
        let me = self.me();
        let m = self.m.lock().unwrap();
        let t = crate::card::now() as u32;
        let node = |num, user, d: (i32, i32), hops_away, ago, battery| from(F::NodeInfo(pb::NodeInfo { num, user: Some(user), position: Some(pb::Position { latitude_i: Some(AT.0 + d.0), longitude_i: Some(AT.1 + d.1), time: t - ago, sats_in_view: 9, ..Default::default() }), snr: 5.5, last_heard: t - ago, device_metrics: Some(pb::DeviceMetrics { battery_level: Some(battery), voltage: Some(4.02), channel_utilization: Some(3.4), air_util_tx: Some(0.6), uptime_seconds: Some(5000) }), hops_away, ..Default::default() }));
        let mut v = vec![from(F::MyInfo(pb::MyNodeInfo { my_node_num: me, ..Default::default() })), node(me, m.user.clone(), if m.user.hw_model == 43 { let f = |x: i32| ((x as u32 & (u32::MAX << 19)) as i32) + (1 << 18); (f(AT.0) - AT.0, f(AT.1) - AT.1) } else { (0, 0) }, None, 3, 84), from(F::Metadata(pb::DeviceMetadata { firmware_version: "2.7.26.demo".into(), hw_model: m.user.hw_model, has_bluetooth: true, ..Default::default() }))];
        v.extend(m.channels.iter().cloned().map(|c| from(F::Channel(c)))); v.extend(m.config.iter().cloned().map(|c| from(F::Config(c)))); v.extend(m.module.iter().cloned().map(|c| from(F::ModuleConfig(c))));
        v.extend(OTHERS.map(|(n, l, s, a, b, h, ago)| node(n, user(n, l, s), (a, b), Some(h), ago, 70)));
        v.push(from(F::ConfigCompleteId(id)));
        v
    }
    fn lively(&mut self) {
        let me = self.me();
        let air = pb::Telemetry { time: 0, variant: Some(pb::telemetry::Variant::EnvironmentMetrics(pb::EnvironmentMetrics { temperature: Some(23.5), lux: Some(41.0), ..Default::default() })) };
        self.out.push_back(packet(me, EVERYONE, pb::PortNum::TelemetryApp, air.encode_to_vec(), 0));
        let say = |f, to, s: &str, c| { let raw = packet(f, to, pb::PortNum::TextMessageApp, s.into(), 0); let mut r = pb::FromRadio::decode(&raw[..]).unwrap(); if let Some(F::Packet(p)) = &mut r.payload_variant { p.channel = c } r.encode_to_vec() };
        self.out.push_back(say(11, EVERYONE, "Καλημέρα! Με ακούς;", 1)); self.out.push_back(say(13, EVERYONE, "Signal is good up here too.", 1)); self.out.push_back(say(12, me, "Hello from the hill", 0));
    }
    fn admin(&mut self, a: A) {
        let mut m = self.m.lock().unwrap();
        match a {
            A::SetOwner(u) => m.user = u,
            A::SetConfig(c) => { let k = crate::card::config_kind(&c); if let Some(x) = m.config.iter_mut().find(|x| crate::card::config_kind(x) == k) { *x = c } }
            A::SetModuleConfig(c) => { let k = crate::card::module_kind(&c); if let Some(x) = m.module.iter_mut().find(|x| crate::card::module_kind(x) == k) { *x = c } }
            A::SetChannel(c) => if let Some(x) = m.channels.iter_mut().find(|x| x.index == c.index) { *x = c } else { m.channels.push(c) },
            A::CommitEditSettings(_) => { m.commits += 1; self.gone = true }
            _ => {}
        }
    }
}
impl Line for Pretend {
    fn send(&mut self, p: &Packed) -> Result<(), String> {
        if self.gone { return Err("lost".into()) }
        match pb::ToRadio::decode(p.bytes()).unwrap().payload_variant.unwrap() {
            T::WantConfigId(id) => { self.out.extend(self.everything(id)); self.lively(); }
            T::Packet(p) => if let Some(P::Decoded(d)) = p.payload_variant.clone() {
                let me = self.me();
                if d.portnum == pb::PortNum::AdminApp as i32 { self.admin(pb::AdminMessage::decode(&d.payload[..]).unwrap().payload_variant.unwrap()) }
                else if d.portnum == pb::PortNum::TracerouteApp as i32 {
                    let way = |r: pb::RouteDiscovery| r.encode_to_vec();
                    if p.to == EVERYONE { for (n, s) in [(12, 22), (11, -14)] { self.out.push_back(direct(packet(n, me, pb::PortNum::TracerouteApp, way(pb::RouteDiscovery { snr_towards: vec![s], ..Default::default() }), p.id))) } }
                    else { self.out.push_back(packet(p.to, me, pb::PortNum::TracerouteApp, way(pb::RouteDiscovery { route: vec![12], snr_towards: vec![22, 9], route_back: vec![12], snr_back: vec![11, 20] }), p.id)) }
                }
                else if d.portnum == pb::PortNum::PositionApp as i32 { let o = OTHERS.iter().find(|o| o.0 == p.to).unwrap_or(&OTHERS[0]); self.out.push_back(packet(p.to, me, pb::PortNum::PositionApp, pb::Position { latitude_i: Some(AT.0 + o.3 + 30_000), longitude_i: Some(AT.1 + o.4), precision_bits: 13, time: crate::card::now() as u32, ..Default::default() }.encode_to_vec(), p.id)) }
                else {
                    let by = if p.to == EVERYONE { me } else { p.to };
                    self.out.push_back(packet(by, me, pb::PortNum::RoutingApp, pb::Routing { variant: Some(pb::routing::Variant::ErrorReason(0)) }.encode_to_vec(), p.id));
                    self.m.lock().unwrap().texts.push(p);
                }
            },
            _ => {}
        }
        Ok(())
    }
    fn read(&mut self, wait: Duration) -> Result<Vec<Vec<u8>>, String> {
        if self.gone { return Err("lost".into()) }
        if self.out.is_empty() { std::thread::sleep(wait) }
        Ok(self.out.drain(..).collect())
    }
}
