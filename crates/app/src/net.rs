//! Devices with Wi-Fi or a network plug. The same messages as on the cable, through port 4403 of the home network.
use crate::{link::Line, wire::{Packed, Splitter}};
use serde::Serialize;
use std::{io::{ErrorKind, Read, Write}, net::{TcpStream, ToSocketAddrs}, time::{Duration, Instant}};
use windows::{Devices::Enumeration::{DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher}, Foundation::{IPropertyValue, TypedEventHandler}, core::{HSTRING, Interface, Ref}};

const PORT: u16 = 4403;
/// "192.168.1.20", "meshtastic.local" or either with ":port"; never a web address.
pub fn host(s: &str) -> Result<(String, u16), String> {
    let s = s.trim();
    let (h, p) = match s.rsplit_once(':') { Some((h, p)) => (h, p.parse().map_err(|_| "bad_host")?), None => (s, PORT) };
    if h.is_empty() || h.len() > 100 || p == 0 || !h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) { return Err("bad_host".into()) }
    Ok((h.into(), p))
}
pub struct Net { s: TcpStream, split: Splitter }
impl Net {
    pub fn open(at: &str) -> Result<Self, String> {
        let (h, p) = host(at)?;
        let all: Vec<_> = (h.as_str(), p).to_socket_addrs().map_err(|_| "no_host")?.collect();
        let mut s = all.iter().find_map(|a| TcpStream::connect_timeout(a, Duration::from_secs(4)).ok()).ok_or("no_host")?;
        s.set_read_timeout(Some(Duration::from_millis(50))).and_then(|()| s.set_write_timeout(Some(Duration::from_secs(5)))).and_then(|()| s.set_nodelay(true)).map_err(|_| "no_host")?;
        s.write_all(&[0xC3; 32]).map_err(|_| "no_host")?;
        Ok(Self { s, split: Splitter::default() })
    }
}
impl Line for Net {
    fn send(&mut self, p: &Packed) -> Result<(), String> { self.s.write_all(&p.framed()).map_err(|_| "lost".into()) }
    fn read(&mut self, wait: Duration) -> Result<Vec<Vec<u8>>, String> {
        let end = Instant::now() + wait;
        let mut b = [0; 4096];
        loop {
            match self.s.read(&mut b) {
                Ok(0) => return Err("lost".into()),
                Ok(n) => { let v = self.split.add(&b[..n]); if !v.is_empty() { return Ok(v) } }
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(_) => return Err("lost".into()),
            }
            if Instant::now() >= end { return Ok(vec![]) }
        }
    }
}
#[derive(Clone, Serialize, PartialEq, Debug)]
pub struct Near { pub host: String, pub name: String }
/// Asks the home network who offers Meshtastic; Windows itself does the asking.
#[tauri::command(async)]
pub fn search_net() -> Result<Vec<Near>, String> {
    let run = || -> windows::core::Result<Vec<Near>> {
        let ask = HSTRING::from("System.Devices.AepService.ProtocolId:=\"{4526e8c1-8aac-4153-9b16-55e86ada0e54}\" AND System.Devices.Dnssd.Domain:=\"local\" AND System.Devices.Dnssd.ServiceName:=\"_meshtastic._tcp\"");
        let want: windows_collections::IIterable<HSTRING> = vec![HSTRING::from("System.Devices.IpAddress"), HSTRING::from("System.Devices.Dnssd.PortNumber")].into();
        let w: DeviceWatcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(&ask, &want, DeviceInformationKind::AssociationEndpointService)?;
        let (tx, rx) = std::sync::mpsc::channel();
        w.Added(&TypedEventHandler::new(move |_, d: Ref<DeviceInformation>| {
            let d = d.ok()?;
            let get = |k: &str| d.Properties()?.Lookup(&HSTRING::from(k))?.cast::<IPropertyValue>();
            let mut ips = windows::core::Array::<HSTRING>::new();
            get("System.Devices.IpAddress")?.GetStringArray(&mut ips)?;
            let port = get("System.Devices.Dnssd.PortNumber").and_then(|p| p.GetUInt16()).unwrap_or(PORT);
            if let Some(ip) = ips.iter().map(|s| s.to_string()).find(|s| s.parse::<std::net::Ipv4Addr>().is_ok()) { let _ = tx.send(Near { host: if port == PORT { ip } else { format!("{ip}:{port}") }, name: d.Name()?.to_string() }); }
            Ok(())
        }))?;
        // Without somebody who listens to these, Windows tells nothing.
        w.Updated(&TypedEventHandler::new(|_, _: Ref<DeviceInformationUpdate>| Ok(())))?;
        w.Start()?;
        std::thread::sleep(Duration::from_secs(5));
        w.Stop()?;
        let mut v: Vec<Near> = vec![];
        for n in rx.try_iter() { if !v.contains(&n) { v.push(n) } }
        Ok(v)
    };
    run().map_err(|_| "no_net".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demo::Pretend, wire::{frame, pack}};
    use meshtastic::protobufs::to_radio::PayloadVariant as T;
    #[test]
    fn addresses() {
        assert_eq!(host(" 192.168.1.20 "), Ok(("192.168.1.20".into(), 4403))); assert_eq!(host("mesh.local:5000"), Ok(("mesh.local".into(), 5000)));
        for bad in ["", ":4403", "http://x", "a b", "x:0", "x:99999", "x/y", "ex@mple"] { assert!(host(bad).is_err(), "{bad}") }
    }
    #[test]
    fn talks_through_the_network_with_noise_and_notices_the_end() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let at = l.local_addr().unwrap().to_string();
        let t = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap(); let mut b = [0; 1024]; let mut s = Splitter::default();
            loop { let n = c.read(&mut b).unwrap(); if !s.add(&b[..n]).is_empty() { break } }
            for m in Pretend::new().everything(5) { c.write_all(b"DEBUG | noise\r\n").unwrap(); c.write_all(&frame(&m)).unwrap(); }
        });
        let mut n = Net::open(&at).unwrap(); n.send(&pack(T::WantConfigId(5), 0).unwrap()).unwrap();
        let mut c = crate::card::Card::new(false);
        let e = loop { match n.read(Duration::from_millis(200)) { Ok(v) => for m in v { c.take(&m); }, Err(e) => break e } };
        t.join().unwrap(); assert_eq!(e, "lost"); assert!(c.complete && c.nodes.len() == 5);
    }
}
