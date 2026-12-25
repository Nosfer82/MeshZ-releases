//! What goes over the cable, and the one gate for everything that is sent to the card.
use meshtastic::{Message, protobufs::{self as pb, admin_message::PayloadVariant as A, config::PayloadVariant as C, mesh_packet, to_radio::PayloadVariant as T}};

pub const LONGEST: usize = 512;
/// As much as every program in the mesh can show.
pub const TEXT_BYTES: usize = 200;
pub const EVERYONE: u32 = u32::MAX;

/// Bytes that passed the gate. Only `pack` can make them, and only these can be sent.
pub struct Packed(Vec<u8>);
impl Packed {
    pub fn bytes(&self) -> &[u8] { &self.0 }
    /// With the four bytes in front that the cable needs.
    pub fn framed(&self) -> Vec<u8> { frame(&self.0) }
}
pub fn frame(b: &[u8]) -> Vec<u8> {
    let mut v = vec![0x94, 0xC3, (b.len() >> 8) as u8, b.len() as u8];
    v.extend_from_slice(b);
    v
}

/// Knows six things: read the state, a plain heartbeat, a text, the call "who hears me", a question to one node (its way, its place), and settings for the card itself. All else is refused.
pub fn pack(t: T, me: u32) -> Result<Packed, String> {
    if !allowed(&t, me) { return Err("not_allowed".into()) }
    let b = pb::ToRadio { payload_variant: Some(t) }.encode_to_vec();
    if b.len() > LONGEST { return Err("too_long".into()) }
    Ok(Packed(b))
}
/// The bands of Europe, by the numbers of the newest definitions. MeshZ never changes the region of a device, and sends nothing with any other.
pub fn legal(region: i32) -> bool { REGIONS.contains(&region) }
const REGIONS: [i32; 4] = [3, 2, 29, 32];
/// Names that came after the definitions MeshZ was built with.
pub fn region_name(region: i32) -> Option<String> { [(29, "EU_866"), (32, "EU_N_868")].iter().find(|r| r.0 == region).map(|r| r.1.to_string()) }
fn allowed(t: &T, me: u32) -> bool {
    match t {
        T::WantConfigId(n) => *n != 0 && !(69420..=69429).contains(n),
        // Another number would make the card call out to the whole mesh.
        T::Heartbeat(h) => h.nonce == 0,
        T::Packet(p) => {
            let Some(mesh_packet::PayloadVariant::Decoded(d)) = &p.payload_variant else { return false };
            if d.portnum == pb::PortNum::TextMessageApp as i32 {
                return p.to != 0 && p.to != me && p.id != 0 && p.channel < 8 && (1..=TEXT_BYTES).contains(&d.payload.len()) && std::str::from_utf8(&d.payload).is_ok();
            }
            if d.portnum == pb::PortNum::TracerouteApp as i32 {
                // To everyone only as far as the card itself reaches: nobody passes it on.
                return d.want_response && d.payload.is_empty() && !p.want_ack && p.id != 0 && p.channel < 8 && p.to != 0 && p.to != me && if p.to == EVERYONE { p.hop_limit == 0 } else { (1..=7).contains(&p.hop_limit) };
            }
            if d.portnum == pb::PortNum::PositionApp as i32 {
                // One node only. The own place goes along only as rough as the channel says.
                return d.want_response && p.id != 0 && p.channel < 8 && p.to != 0 && p.to != me && p.to != EVERYONE && (d.payload.is_empty() || pb::Position::decode(&d.payload[..]).is_ok_and(|x| (1..=32).contains(&x.precision_bits)));
            }
            d.portnum == pb::PortNum::AdminApp as i32 && me != 0 && p.to == me && pb::AdminMessage::decode(&d.payload[..]).is_ok_and(|a| match a.payload_variant {
                Some(A::BeginEditSettings(true) | A::CommitEditSettings(true) | A::SetOwner(_) | A::SetModuleConfig(_)) => true,
                // The first channel stays the main one, and only it.
                Some(A::SetChannel(c)) => (0..8).contains(&c.index) && (c.index == 0) == (c.role == 1) && (0..=2).contains(&c.role),
                Some(A::SetConfig(c)) => match c.payload_variant {
                    Some(C::Lora(l)) => legal(l.region) && !l.override_duty_cycle && l.override_frequency == 0.0,
                    Some(C::Device(_) | C::Position(_) | C::Power(_) | C::Network(_) | C::Display(_) | C::Bluetooth(_)) => true,
                    _ => false,
                },
                _ => false,
            })
        }
        _ => false,
    }
}

/// Finds the messages in what the cable brings; anything between them is the card's own chatter.
#[derive(Default)]
pub struct Splitter(Vec<u8>);
impl Splitter {
    pub fn add(&mut self, b: &[u8]) -> Vec<Vec<u8>> {
        self.0.extend_from_slice(b);
        let mut out = vec![];
        loop {
            let Some(i) = self.0.windows(2).position(|w| w == [0x94, 0xC3]) else {
                let keep = usize::from(self.0.last() == Some(&0x94));
                self.0.drain(..self.0.len() - keep);
                return out;
            };
            self.0.drain(..i);
            if self.0.len() < 4 { return out }
            let n = (self.0[2] as usize) << 8 | self.0[3] as usize;
            if n > LONGEST { self.0.drain(..1); continue }
            if self.0.len() < 4 + n { return out }
            out.push(self.0[4..4 + n].to_vec());
            self.0.drain(..4 + n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ME: u32 = 77;
    pub fn packet(port: pb::PortNum, to: u32, payload: Vec<u8>) -> T {
        T::Packet(pb::MeshPacket { to, id: 5, payload_variant: Some(mesh_packet::PayloadVariant::Decoded(pb::Data { portnum: port as i32, payload, ..Default::default() })), ..Default::default() })
    }
    fn admin(a: A) -> T { packet(pb::PortNum::AdminApp, ME, pb::AdminMessage { payload_variant: Some(a), ..Default::default() }.encode_to_vec()) }
    fn ok(t: T) -> bool { pack(t, ME).is_ok() }

    #[test]
    fn finds_messages_in_noise_and_in_pieces() {
        let mut all = b"INFO | boot\r\n\x94".to_vec();
        all.extend(frame(b"hello")); all.extend(b"noise\x94\xC3\xFF\xFFx"); all.extend(frame(b"")); all.extend(frame(&[7; 512]));
        for step in [1, 2, 3, 7, 1000] {
            let mut s = Splitter::default();
            let got: Vec<_> = all.chunks(step).flat_map(|c| s.add(c)).collect();
            assert_eq!(got, [b"hello".to_vec(), vec![], vec![7; 512]], "pieces of {step}");
        }
    }
    #[test]
    fn the_gate_lets_only_known_things_through() {
        assert!(ok(T::WantConfigId(1)) && !ok(T::WantConfigId(0)) && !ok(T::WantConfigId(69420)));
        assert!(ok(T::Heartbeat(pb::Heartbeat { nonce: 0 })) && !ok(T::Heartbeat(pb::Heartbeat { nonce: 1 })));
        assert!(!ok(T::Disconnect(true)));
        assert!(ok(packet(pb::PortNum::TextMessageApp, EVERYONE, "Γεια".into())));
        assert!(!ok(packet(pb::PortNum::TextMessageApp, EVERYONE, vec![])) && !ok(packet(pb::PortNum::TextMessageApp, EVERYONE, vec![65; 201])) && !ok(packet(pb::PortNum::TextMessageApp, 0, "x".into())));
        for p in [pb::PortNum::PositionApp, pb::PortNum::NodeinfoApp, pb::PortNum::TracerouteApp, pb::PortNum::RemoteHardwareApp] { assert!(!ok(packet(p, EVERYONE, vec![1]))) }
    }
    #[test]
    fn calls_and_questions_are_kept_small() {
        let ask = |port: pb::PortNum, to, hops, payload: Vec<u8>, want| { let T::Packet(mut p) = packet(port, to, payload) else { panic!() }; p.hop_limit = hops; if let Some(mesh_packet::PayloadVariant::Decoded(d)) = &mut p.payload_variant { d.want_response = want } ok(T::Packet(p)) };
        use pb::PortNum::{PositionApp as Place, TracerouteApp as Way};
        assert!(ask(Way, EVERYONE, 0, vec![], true) && !ask(Way, EVERYONE, 1, vec![], true) && !ask(Way, EVERYONE, 0, vec![], false) && !ask(Way, EVERYONE, 0, vec![1], true));
        assert!(ask(Way, 5, 3, vec![], true) && !ask(Way, 5, 0, vec![], true) && !ask(Way, 5, 8, vec![], true) && !ask(Way, ME, 3, vec![], true));
        let place = |precision_bits| pb::Position { latitude_i: Some(1), longitude_i: Some(1), precision_bits, ..Default::default() }.encode_to_vec();
        assert!(ask(Place, 5, 3, vec![], true) && ask(Place, 5, 3, place(13), true) && !ask(Place, 5, 3, place(0), true) && !ask(Place, EVERYONE, 0, vec![], true) && !ask(Place, 5, 3, vec![], false));
    }
    #[test]
    fn the_main_channel_stays_the_main_one() {
        let c = |index, role| ok(admin(A::SetChannel(pb::Channel { index, role, settings: None })));
        assert!(c(0, 1) && c(1, 2) && c(7, 0) && !c(0, 2) && !c(0, 0) && !c(1, 1) && !c(8, 2) && !c(-1, 2));
    }
    #[test]
    fn no_reset_restart_firmware_keys_or_other_region() {
        for a in [A::RebootSeconds(1), A::ShutdownSeconds(1), A::FactoryResetDevice(1), A::FactoryResetConfig(1), A::NodedbReset(true), A::EnterDfuModeRequest(true), A::RebootOtaSeconds(1), A::RemoveByNodenum(1), A::SetTimeOnly(1)] { assert!(!ok(admin(a))) }
        let cfg = |c| admin(A::SetConfig(pb::Config { payload_variant: Some(c) }));
        assert!(!ok(cfg(C::Security(Default::default()))));
        let lora = |region: pb::config::lo_ra_config::RegionCode, over| cfg(C::Lora(pb::config::LoRaConfig { region: region as i32, override_duty_cycle: over, ..Default::default() }));
        use pb::config::lo_ra_config::RegionCode as R;
        assert!(ok(lora(R::Eu868, false)) && !ok(lora(R::Eu868, true)) && !ok(lora(R::Us, false)) && !ok(lora(R::Unset, false)));
        assert!(ok(cfg(C::Bluetooth(Default::default()))));
        // Settings of somebody else's card.
        let T::Packet(mut p) = admin(A::BeginEditSettings(true)) else { panic!() };
        p.to = 78;
        assert!(!ok(T::Packet(p)));
    }
}
