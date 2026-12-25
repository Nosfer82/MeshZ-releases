//! Devices on a cable.
use crate::{link::Line, wire::{Packed, Splitter}};
use serde::Serialize;
use serialport::{SerialPort, SerialPortType};
use std::{io::{ErrorKind, Read, Write}, time::{Duration, Instant}};

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A number that Meshtastic's own boards use.
    Sure,
    /// A common chip that also sits in 3D printers and other things. Never opened without the person's word.
    Maybe,
    /// It waits for new firmware and cannot talk now.
    Update,
}
/// From the board files of firmware 2.7.26 and the list of Meshtastic's Python program.
pub fn kind(vid: u16, pid: u16) -> Option<Kind> {
    Some(match (vid, pid) {
        (0x239A, 0x8029 | 0x802A | 0x4404 | 0x4405 | 0x8071 | 0x809F | 0x80B3 | 0x810B | 0x810C | 0xCAFE) | (0x2886, 0x0057 | 0x0059 | 0x1667 | 0x1668 | 0x8057 | 0x8059) | (0x16D0, 0x1178) => Kind::Sure,
        (0x239A, 0x0000..=0x01FF) | (0x2886, 0x0044 | 0x0045) | (0x2E8A, 0x0003) => Kind::Update,
        // CP210x, CH34x and CH91xx, FTDI, Espressif, Raspberry, Seeed
        (0x10C4, 0xEA60 | 0xEA70 | 0xEA71) | (0x1A86, 0x7522 | 0x7523 | 0x5523 | 0x55D2 | 0x55D3 | 0x55D4) | (0x0403, 0x6001 | 0x6010 | 0x6011 | 0x6014 | 0x6015) | (0x303A, _) | (0x2E8A, _) | (0x2886, _) => Kind::Maybe,
        _ => return None,
    })
}
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Port { pub port: String, /** the same one after it was taken off and on */ pub id: String, pub kind: Kind, pub name: String }
pub fn ports() -> Vec<Port> {
    let mut v: Vec<Port> = serialport::available_ports().unwrap_or_default().into_iter().filter_map(|p| {
        let SerialPortType::UsbPort(u) = p.port_type else { return None };
        // Windows writes the port into the name too.
        let name = u.product.unwrap_or_default().split(" (COM").next().unwrap_or("").to_string();
        Some(Port { id: id(u.vid, u.pid, u.serial_number.as_deref(), &p.port_name), kind: kind(u.vid, u.pid)?, port: p.port_name, name })
    }).collect();
    v.sort_by(|a, b| a.port.len().cmp(&b.port.len()).then(a.port.cmp(&b.port)));
    v
}
/// Cheap chips have no number of their own; then only the port tells them apart.
fn id(vid: u16, pid: u16, serial: Option<&str>, port: &str) -> String {
    let s = serial.unwrap_or("");
    if s.len() >= 6 && !s.contains('&') { format!("{vid:04X}:{pid:04X}:{s}") } else { format!("{vid:04X}:{pid:04X}@{port}") }
}
pub fn find(port: &str, id: &str) -> Option<String> { let all = ports(); all.iter().find(|p| p.id == id).or_else(|| all.iter().find(|p| p.port == port && id.is_empty())).map(|p| p.port.clone()) }

pub struct Usb { port: Box<dyn SerialPort>, split: Splitter }
impl Usb {
    pub fn open(name: &str) -> Result<Self, String> {
        // Never another speed: 1200 tells many devices to wait for new firmware.
        let mut port = serialport::new(name, 115_200).timeout(Duration::from_millis(50)).open().map_err(|e| if matches!(e.kind(), serialport::ErrorKind::Io(ErrorKind::PermissionDenied)) || e.to_string().contains("denied") { "busy" } else { "no_open" })?;
        // In this order: on boards with an ESP32 the other one would start them again.
        port.write_data_terminal_ready(true).and_then(|()| port.write_request_to_send(true)).map_err(|_| "no_open")?;
        // Wakes it, and ends a half message that another program may have left.
        port.write_all(&[0xC3; 32]).map_err(|_| "no_open")?;
        std::thread::sleep(Duration::from_millis(100));
        Ok(Self { port, split: Splitter::default() })
    }
}
impl Line for Usb {
    fn send(&mut self, p: &Packed) -> Result<(), String> { self.port.write_all(&p.framed()).and_then(|()| self.port.flush()).map_err(|_| "lost".into()) }
    fn read(&mut self, wait: Duration) -> Result<Vec<Vec<u8>>, String> {
        let end = Instant::now() + wait;
        let mut b = [0; 4096];
        loop {
            match self.port.read(&mut b) {
                Ok(n) if n > 0 => { let v = self.split.add(&b[..n]); if !v.is_empty() { return Ok(v) } }
                Ok(_) => std::thread::sleep(Duration::from_millis(10)),
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock) => {}
                Err(_) => return Err("lost".into()),
            }
            if Instant::now() >= end { return Ok(vec![]) }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_clear_numbers_are_opened_by_themselves() {
        assert_eq!(kind(0x239A, 0x8029), Some(Kind::Sure)); assert_eq!(kind(0x239A, 0x0029), Some(Kind::Update));
        for (v, p) in [(0x10C4, 0xEA60), (0x1A86, 0x7523), (0x1A86, 0x55D4), (0x303A, 0x1001), (0x2E8A, 0x000F), (0x0403, 0x6001)] { assert_eq!(kind(v, p), Some(Kind::Maybe)) }
        // A Samsung phone and a mouse.
        assert_eq!(kind(0x04E8, 0x6860), None); assert_eq!(kind(0x046D, 0xC52B), None);
        assert_eq!(id(0x239A, 0x8029, Some("ABCDEF0123"), "COM3"), id(0x239A, 0x8029, Some("ABCDEF0123"), "COM9"));
        assert_ne!(id(0x1A86, 0x7523, Some("5&2A&0&3"), "COM3"), id(0x1A86, 0x7523, None, "COM9"));
    }
}
