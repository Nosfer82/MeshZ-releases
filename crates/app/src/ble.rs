//! The card over Bluetooth, with what Windows itself offers.
use crate::{link::Line, wire::Packed};
use serde::Serialize;
use std::{collections::HashMap, sync::{Arc, Mutex, mpsc::{Receiver, channel}}, time::Duration};
use windows::{Devices::{Bluetooth::{Advertisement::*, BluetoothAdapter, BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice, GenericAttributeProfile::*}, Enumeration::*, Radios::RadioState}, Foundation::TypedEventHandler, Storage::Streams::{DataReader, DataWriter}, Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx}, core::{GUID, HSTRING, Ref}};

const SERVICE: GUID = GUID::from_u128(0x6ba1b218_15a8_461f_9fa8_5dcae273eafd);
const FROM: GUID = GUID::from_u128(0x2c55e69e_4993_11ed_b878_0242ac120002);
const TO: GUID = GUID::from_u128(0xf75c76d2_129e_4dad_a1dd_7866124401e7);
const NEWS: GUID = GUID::from_u128(0xed9da18c_a800_4f66_a670_aa7547e34453);

#[derive(Clone, Serialize)]
pub struct Found { pub address: String, pub name: String, pub strength: i16, pub paired: bool }

fn ready() { unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); } }
/// Listens only; nothing is connected.
pub fn search(wait: Duration) -> Result<Vec<Found>, String> {
    ready();
    let on = (|| BluetoothAdapter::GetDefaultAsync()?.join()?.GetRadioAsync()?.join()?.State())();
    if !matches!(on, Ok(RadioState::On)) { return Err("no_bluetooth".into()) }
    let seen: Arc<Mutex<HashMap<u64, (String, i16, bool)>>> = Default::default();
    let put = seen.clone();
    let run = || -> windows::core::Result<()> {
        let w = BluetoothLEAdvertisementWatcher::new()?;
        w.SetScanningMode(BluetoothLEScanningMode::Active)?;
        w.Received(&TypedEventHandler::new(move |_, e: Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            let e = e.ok()?;
            let a = e.Advertisement()?;
            let ours = a.ServiceUuids()?.into_iter().any(|u| u == SERVICE);
            let mut s = put.lock().unwrap();
            let x = s.entry(e.BluetoothAddress()?).or_default();
            // The name and the service come in two different calls.
            let n = a.LocalName()?.to_string();
            if !n.is_empty() { x.0 = n }
            x.1 = e.RawSignalStrengthInDBm()?;
            x.2 |= ours;
            Ok(())
        }))?;
        w.Start()?;
        std::thread::sleep(wait);
        w.Stop()
    };
    run().map_err(|_| "no_bluetooth")?;
    let mut v: Vec<_> = seen.lock().unwrap().iter().filter(|x| x.1.2).map(|(a, (n, s, _))| Found { address: format!("{a:012X}"), name: n.clone(), strength: *s, paired: device(*a).and_then(|d| d.DeviceInformation()?.Pairing()?.IsPaired()).unwrap_or(false) }).collect();
    v.sort_by_key(|f| -f.strength);
    Ok(v)
}
fn device(a: u64) -> windows::core::Result<BluetoothLEDevice> { BluetoothLEDevice::FromBluetoothAddressAsync(a)?.join() }

/// Makes Windows and the card know each other, once.
fn pair(d: &BluetoothLEDevice, pin: Option<String>) -> Result<(), String> {
    // The person said that this device has none.
    if pin.as_deref() == Some("none") { return Ok(()) }
    let p = d.DeviceInformation().and_then(|i| i.Pairing()).map_err(|_| "no_open")?;
    if p.IsPaired().unwrap_or(false) { return Ok(()) }
    let pin = pin.filter(|p| p.len() == 6 && p.bytes().all(|b| b.is_ascii_digit())).ok_or("need_pin")?;
    let r = (|| {
        let c = p.Custom()?;
        c.PairingRequested(&TypedEventHandler::new(move |_, e: Ref<DevicePairingRequestedEventArgs>| {
            let e = e.ok()?;
            // Without a PIN somebody else's device could answer.
            if e.PairingKind()? == DevicePairingKinds::ProvidePin { e.AcceptWithPin(&HSTRING::from(&pin))? }
            Ok(())
        }))?;
        c.PairWithProtectionLevelAsync(DevicePairingKinds::ProvidePin, DevicePairingProtectionLevel::EncryptionAndAuthentication)?.join()?.Status()
    })().map_err(|_: windows::core::Error| "no_pair")?;
    match r { DevicePairingResultStatus::Paired | DevicePairingResultStatus::AlreadyPaired => Ok(()), DevicePairingResultStatus::AuthenticationFailure | DevicePairingResultStatus::RejectedByHandler | DevicePairingResultStatus::InvalidCeremonyData => Err("wrong_pin".into()), _ => Err("no_pair".into()) }
}

pub struct Ble { device: BluetoothLEDevice, _session: GattSession, service: GattDeviceService, from: GattCharacteristic, to: GattCharacteristic, bell: Receiver<()>, first: bool }
impl Ble {
    pub fn open(address: &str, pin: Option<String>) -> Result<Self, String> {
        ready();
        let d = u64::from_str_radix(address, 16).ok().and_then(|a| device(a).ok()).ok_or("not_near")?;
        pair(&d, pin)?;
        let go = || -> windows::core::Result<Self> {
            let session = GattSession::FromDeviceIdAsync(&d.BluetoothDeviceId()?)?.join()?;
            session.SetMaintainConnection(true)?;
            let service = d.GetGattServicesForUuidWithCacheModeAsync(SERVICE, BluetoothCacheMode::Uncached)?.join()?.Services()?.GetAt(0)?;
            let get = |id| service.GetCharacteristicsForUuidWithCacheModeAsync(id, BluetoothCacheMode::Uncached)?.join()?.Characteristics()?.GetAt(0);
            let (from, to, news) = (get(FROM)?, get(TO)?, get(NEWS)?);
            let (tx, bell) = channel();
            news.ValueChanged(&TypedEventHandler::new(move |_, _| { let _ = tx.send(()); Ok(()) }))?;
            if news.WriteClientCharacteristicConfigurationDescriptorAsync(GattClientCharacteristicConfigurationDescriptorValue::Notify)?.join()? != GattCommunicationStatus::Success { return Err(windows::core::Error::empty()) }
            Ok(Self { device: d.clone(), _session: session, service, from, to, bell, first: true })
        };
        go().map_err(|_| "no_open".into())
    }
}
impl Line for Ble {
    fn send(&mut self, p: &Packed) -> Result<(), String> {
        let r = (|| { let w = DataWriter::new()?; w.WriteBytes(p.bytes())?; self.to.WriteValueWithOptionAsync(&w.DetachBuffer()?, GattWriteOption::WriteWithResponse)?.join() })().map_err(|_: windows::core::Error| "lost")?;
        self.first = true;
        if r == GattCommunicationStatus::Success { Ok(()) } else { Err("lost".into()) }
    }
    fn read(&mut self, wait: Duration) -> Result<Vec<Vec<u8>>, String> {
        // The bell rings when something new waits; after sending, look without it.
        if !std::mem::take(&mut self.first) && self.bell.recv_timeout(wait).is_err() {
            return if self.device.ConnectionStatus().is_ok_and(|s| s == BluetoothConnectionStatus::Connected) { Ok(vec![]) } else { Err("lost".into()) };
        }
        while self.bell.try_recv().is_ok() {}
        let mut out = vec![];
        while out.len() < 32 {
            let b = (|| {
                let r = self.from.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)?.join()?;
                if r.Status()? != GattCommunicationStatus::Success { return Err(windows::core::Error::empty()) }
                let d = DataReader::FromBuffer(&r.Value()?)?;
                let mut b = vec![0; d.UnconsumedBufferLength()? as usize];
                d.ReadBytes(&mut b)?;
                Ok(b)
            })().map_err(|_| "lost")?;
            if b.is_empty() { return Ok(out) }
            out.push(b);
        }
        self.first = true; // more may wait
        Ok(out)
    }
}
impl Drop for Ble { fn drop(&mut self) { let _ = self.service.Close(); let _ = self._session.Close(); let _ = self.device.Close(); } }
