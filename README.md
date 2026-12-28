# MeshZ

Reads and controls Meshtastic radio devices from a Windows PC: messages, map, who is near, settings, several devices at the same time. By USB, Bluetooth or Wi-Fi, in Greek and English.

*Διαβάζει και χειρίζεται συσκευές Meshtastic από τον υπολογιστή: μηνύματα, χάρτης, ποιος είναι κοντά, ρυθμίσεις, πολλές συσκευές μαζί. Με USB, Bluetooth ή Wi-Fi, στα ελληνικά και στα αγγλικά.*

![The overview of a device: card, sensors, map and messages](docs/pictures/overview.png)

| | |
|---|---|
| ![Who is near me](docs/pictures/near.png)<br>*Who is near me* | ![Messages](docs/pictures/messages.png)<br>*Messages to a channel or one person* |
| ![History](docs/pictures/history.png)<br>*Battery, temperature, light and signal over time* | ![Channels](docs/pictures/channels.png)<br>*Channels, shared by QR code or link* |
| ![In Greek, dark](docs/pictures/dark-greek.png)<br>*In Greek, dark* | ![The installer](docs/pictures/installer.png)<br>*The installer* |

The devices, people and places in these pictures are made up.

## Install

You need Windows 10 or 11 (64-bit) and a Meshtastic device.

1. Download **MeshZ-Setup.exe** from [Releases](../../releases/latest).
2. Open it and press **Install**. It needs no administrator rights and makes a shortcut on the desktop and in the Start menu.
3. Windows may say "Windows protected your PC", because the program is not signed. Press **More info**, then **Run anyway**.

**Without installing:** download the `MeshZ-…-portable.zip`, unpack all of it, for example on a USB stick, and open `MeshZ.exe`. Its messages, history and backups stay in the folder `data` beside it: do not give that folder to others.

**The first device:**
- **USB:** use a cable that also carries data. Many devices connect by themselves; boards with a common USB chip are shown as "possible device" and connect when you press them.
- **Bluetooth:** disconnect the device in the phone app first, then Search. Without a screen its PIN is 123456 from the factory.
- **Wi-Fi:** Search, or type the address of the device.

Use the phone or the PC, not both together: each new message goes only to the one that reads it first.

**Update:** MeshZ tells you when a new version is out and installs it when you press Update. It asks GitHub once a day, and Settings can turn that off. A portable copy opens the page instead. At an update everything stays. **Remove:** Windows Settings > Apps > MeshZ.

*Εγκατάσταση: κατέβασε το MeshZ-Setup.exe από τα [Releases](../../releases/latest), άνοιξέ το και πάτησε «Εγκατάσταση». Αν τα Windows δείξουν προειδοποίηση, πάτησε «Περισσότερες πληροφορίες» και «Εκτέλεση ούτως ή άλλως». Μετά σύνδεσε τη συσκευή με καλώδιο που περνά και δεδομένα.*

## What it does
- **Overview, map, nodes, messages.** Rough positions are shown as rough. Map pictures from OpenStreetMap only when switched on.
- **Who is near me, route check, ask for a position, range test.** They send on the mesh, and only when you press.
- **History** of battery, temperature, light and signal; your track, when switched on, kept locked on the PC.
- **Channels:** make, join by link, share by QR code, delete, how exactly your position is told.
- **Settings of the device,** with a backup first, old and new side by side, and a check afterwards. The radio region is never changed, and MeshZ sends only in European ones.
- **For AI agents:** `MeshZ.exe --mcp` lets them read, never send or change.

Not in it: firmware updates, reset, MeshCore devices.

**How far it is tested (0.5.0):** a real SenseCAP T1000-E by USB: reading, changing a setting, adding channels. Everything else, also Bluetooth, Wi-Fi, other devices and several at once, was tried only with pretend devices.

## Build
```
cargo test
node crates/app/ui-tests/words.mjs      (also map.mjs and chart.mjs)
cargo build --release
powershell -File package.ps1            (the portable zip and MeshZ-Setup.exe)
node crates/app/ui-tests/setup.mjs      (installs, updates and removes it for real, in a temporary folder)
```
Try it without a device: `MESHZ_DEMO=1` (2 or 3 for more pretend devices; nothing leaves the PC). `MESHZ_DATA` chooses another data folder. After a change of the crates: `python data-tools/make_licences.py`.

Everything that goes to a device passes one gate, `crates/app/src/wire.rs`; `fleet.rs` holds the devices, `link.rs` talks with one, `usb.rs`, `ble.rs` and `net.rs` are the ways.

## Licence and legal
GNU General Public License, version 3 (see LICENSE), because MeshZ contains Meshtastic's message definitions. The whole source code of the program is on this page, and with every release. Other parts: THIRD-PARTY.txt and `licences`.

Once a day MeshZ asks GitHub whether there is a new version, which Settings can turn off; nothing about you or your devices is sent. MeshZ comes without any warranty. You are responsible for following the radio rules of your country; other people can hear what your device sends, and on public channels they can read it.

Meshtastic is a registered trademark of Meshtastic LLC. MeshZ is not made or endorsed by Meshtastic, Seeed Studio or any other maker of devices.
