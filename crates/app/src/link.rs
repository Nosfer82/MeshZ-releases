//! The thread that talks with the card, and what the window may ask of it.
use crate::{ble, book::Note, fleet::Fleet, net, card::{Ask, Card, now}, channels, demo, diary::Spot, edit::{self, Plan, Wish}, usb, wire::{self, Packed, pack}};
use meshtastic::{Message, protobufs::{self as pb, admin_message::PayloadVariant as A, mesh_packet, to_radio::PayloadVariant as T}};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::hash_map::RandomState, hash::{BuildHasher, Hasher}, sync::{Arc, Mutex, MutexGuard, atomic::{AtomicU32, Ordering}, mpsc::{Receiver, Sender, channel}}, time::{Duration, Instant}};
use tauri::{AppHandle, State};

/// One way to the card: the cable, Bluetooth, or the pretend card.
pub trait Line: Send {
    fn send(&mut self, p: &Packed) -> Result<(), String>;
    /// Whole messages, or nothing when `wait` is over.
    fn read(&mut self, wait: Duration) -> Result<Vec<Vec<u8>>, String>;
}
#[derive(Clone, PartialEq, Deserialize, Serialize, Debug)]
#[serde(tag = "by", rename_all = "lowercase")]
pub enum Way { /** `id` stays the same when Windows gives the port another number. */ Usb { port: String, id: String }, Ble { address: String, name: String }, /** Wi-Fi or network cable */ Net { host: String }, Demo { n: u32 } }
impl Way {
    pub fn key(&self) -> String { match self { Way::Usb { id, .. } => format!("usb:{id}"), Way::Ble { address, .. } => format!("ble:{address}"), Way::Net { host } => format!("net:{}", host.to_lowercase()), Way::Demo { n } => format!("demo:{n}") } }
    fn usb(&self) -> bool { matches!(self, Way::Usb { .. }) }
    fn demo(&self) -> bool { matches!(self, Way::Demo { .. }) }
}

pub enum Order { /** A text, and its number in the book. */ Send(Packed, u32), /** A question to the mesh. */ Ask(Packed, u32), /** Settings: afterwards the card starts again and is read again. */ Write(Vec<Packed>), Stop }

#[derive(Default)]
pub struct Shared {
    pub card: Card,
    /// "off", "waiting" (for the cable), "opening", "reading", "live", "writing"
    pub state: &'static str,
    pub why: Option<String>,
    pub way: Option<Way>,
    orders: Option<Sender<Order>>,
    /// What must be true after the writing.
    check: Option<Check>,
    /// The last call of the kind the card allows only every 30 seconds.
    called: Option<Instant>,
    pub range: Option<Range>,
}
/// Calls again and again while the person walks.
pub struct Range { until: Instant, next: Instant, pub why: Option<&'static str> }
enum Check { Wish(Wish), Copy(String), Channels(Vec<pb::Channel>, Vec<String>) }
pub type Hub = Arc<Hubs>;
#[derive(Default)]
pub struct Hubs { s: Mutex<Shared>, turn: AtomicU32, pub pretend: Mutex<Option<demo::Pretend>> }
impl Hubs { pub fn lock(&self) -> MutexGuard<'_, Shared> { self.s.lock().unwrap_or_else(|e| e.into_inner()) } }

/// Tells the window. In tests there is none.
pub trait Tell: Send + Sync + 'static {
    fn tell(&self, what: &str, v: Value);
    /// For Windows' own notifications: "text" (who, what) or "met" (who).
    fn news(&self, _what: &str, _who: &str, _text: &str) {}
    fn tracking(&self) -> bool { false }
    /// This device is connected already in another way.
    fn twice(&self, _me: u32) -> bool { false }
    /// It answered as a Meshtastic device.
    fn known(&self, _name: &str) {}
}
pub fn view(s: &Shared) -> Value { json!({"state": if s.state.is_empty() { "off" } else { s.state }, "why": s.why, "way": s.way, "card": (s.card.me != 0).then(|| s.card.view())}) }
/// Numbers for messages must not repeat, also after a new start.
pub fn number() -> u32 { loop { let n = RandomState::new().build_hasher().finish() as u32; if n > 0xFFFF && !(69420..=69429).contains(&n) { return n } } }

const PATIENCE: Duration = Duration::from_secs(40);
const HEARTBEAT: Duration = Duration::from_secs(300);
/// The card refuses more calls than this.
const BETWEEN: Duration = Duration::from_secs(31);
const RANGE_EVERY: Duration = Duration::from_secs(60);
const RANGE_LONGEST: Duration = Duration::from_secs(30 * 60);

/// Starts talking. The old conversation, if any, ends first.
pub fn start(hub: &Hub, tell: Arc<dyn Tell>, way: Way, pin: Option<String>, restart: Duration) {
    let turn = hub.turn.fetch_add(1, Ordering::SeqCst) + 1;
    let (tx, rx) = channel();
    {
        let mut s = hub.lock();
        if let Some(o) = s.orders.replace(tx) { let _ = o.send(Order::Stop); }
        let _ = s.card.diary.save();
        s.card = Card::new(!way.demo());
        s.range = None;
        s.check = None; s.why = None; s.way = Some(way.clone()); s.state = if way.usb() { "waiting" } else { "opening" };
        tell.tell("card", view(&s)); tell.tell("talk", json!([]));
    }
    let hub = hub.clone();
    std::thread::spawn(move || run(hub, tell, way, pin, rx, turn, restart));
}
pub fn stop(hub: &Hub, tell: &dyn Tell) {
    hub.turn.fetch_add(1, Ordering::SeqCst);
    let mut s = hub.lock();
    if let Some(o) = s.orders.take() { let _ = o.send(Order::Stop); }
    s.state = "off"; s.way = None; s.why = None; let _ = s.card.diary.save(); s.card = Card::default(); s.check = None; s.range = None;
    tell.tell("card", view(&s)); tell.tell("talk", json!([]));
}

fn open(hub: &Hub, way: &Way, pin: Option<String>) -> Result<Box<dyn Line>, String> {
    Ok(match way {
        Way::Usb { port, id } => Box::new(usb::Usb::open(&usb::find(port, id).ok_or("no_cable")?)?),
        Way::Net { host } => Box::new(net::Net::open(host)?),
        Way::Ble { address, .. } => Box::new(ble::Ble::open(address, pin)?),
        Way::Demo { n } => { let mut p = hub.pretend.lock().unwrap(); let p = p.get_or_insert_with(|| demo::Pretend::number(*n)); Box::new(p.again()) }
    })
}
fn run(hub: Hub, tell: Arc<dyn Tell>, way: Way, pin: Option<String>, rx: Receiver<Order>, turn: u32, restart: Duration) {
    let mine = || hub.turn.load(Ordering::SeqCst) == turn;
    let set = |state: &'static str, why: Option<String>| { let mut s = hub.lock(); if mine() && (s.state != state || s.why != why) { s.state = state; s.why = why; tell.tell("card", view(&s)); } };
    let mut tries = 0;
    while mine() {
        let e = match open(&hub, &way, pin.clone()) {
            Err(e) => e,
            Ok(mut line) => match talk(&hub, &*tell, &mut *line, &rx, &mine, &set, restart) {
                Ok(()) => return,
                Err(e) => { if e == "again" || hub.lock().card.complete { tries = 0 } e }
            },
        };
        if !mine() { return }
        // A wrong PIN is never tried twice by itself.
        if matches!(e.as_str(), "need_pin" | "wrong_pin" | "no_pair" | "not_near" | "twice" | "bad_host") { set("off", Some(e)); let mut s = hub.lock(); if mine() { s.orders = None; } return }
        let writing = hub.lock().check.is_some();
        tries += 1;
        if writing && tries > 40 { hub.lock().check = None; tell.tell("written", json!({"ok": false, "why": "no_return"})); }
        if !way.usb() && !writing && tries > 5 { set("off", Some(e)); return }
        if !writing && e != "again" { set(if way.usb() { "waiting" } else { "opening" }, (e != "no_cable" && e != "lost").then_some(e)); }
        // Nobody can answer now.
        let end = Instant::now() + Duration::from_millis(1500).min(restart.max(Duration::from_millis(20)));
        while Instant::now() < end { if let Ok(Order::Stop) = rx.recv_timeout(Duration::from_millis(100).min(restart)) { return } }
    }
}
fn talk(hub: &Hub, tell: &dyn Tell, line: &mut dyn Line, rx: &Receiver<Order>, mine: &dyn Fn() -> bool, set: &dyn Fn(&'static str, Option<String>), restart: Duration) -> Result<(), String> {
    hub.lock().card.begin();
    let writing = hub.lock().check.is_some();
    if !writing { set("reading", None); }
    line.send(&pack(T::WantConfigId(number()), 0)?)?;
    // A board with Wi-Fi may start again when its cable is opened, and then has not heard the question.
    let (mut asked_again, mut anything, mut checked) = (Instant::now(), false, false);
    let (begun, mut beat, mut drawn) = (Instant::now(), Instant::now(), Instant::now());
    let mut due = false;
    let (mut again, mut saved, mut reading) = (Instant::now(), Instant::now(), true);
    loop {
        if !mine() { return Ok(()) }
        let got = line.read(Duration::from_millis(200))?;
        let mut fresh = false;
        if got.is_empty() && !anything && asked_again.elapsed() > Duration::from_secs(6) { line.send(&pack(T::WantConfigId(number()), 0)?)?; asked_again = Instant::now(); }
        if !got.is_empty() {
            anything = true;
            let mut s = hub.lock();
            if !mine() { return Ok(()) }
            let (mut talked, mut asked) = (false, false);
            s.card.diary.tracking = tell.tracking();
            for raw in &got {
                let n = s.card.take(raw);
                due |= n.card; talked |= n.talk; fresh |= n.fresh; asked |= n.asks;
                if n.fresh && let Some(x) = s.card.book.notes.last() { let who = s.card.nodes.get(&x.from).and_then(|n| n.user.as_ref()).map_or(format!("!{:08x}", x.from), |u| u.long_name.clone()); tell.news("text", &who, &x.text.clone()); }
                if n.complete {
                    s.state = "live"; s.why = None; reading = false;
                    if let Some(c) = s.check.take() {
                        let left = match &c { Check::Wish(w) => edit::plan(&s.card, w), Check::Copy(f) => edit::back(&s.card, f), Check::Channels(all, gone) => if channels::reached(&s.card, all) { s.card.book.forget(gone); talked = true; Ok(Plan::default()) } else { Ok(Plan { rows: vec![("channels".into(), Value::Null, Value::Null)], parts: vec![A::BeginEditSettings(true)] }) } };
                        tell.tell("card", view(&s));
                        tell.tell("written", match left { Ok(p) if p.parts.is_empty() => json!({"ok": true}), Ok(p) => json!({"ok": false, "why": "differs", "rows": p.rows.iter().map(|r| &r.0).collect::<Vec<_>>()}), Err(e) => json!({"ok": false, "why": e}) });
                    }
                }
            }
            for who in std::mem::take(&mut s.card.met) { tell.news("met", &who, ""); }
            if asked { tell.tell("asks", json!(s.card.asks)); }
            if talked { let _ = s.card.book.save(); tell.tell("talk", json!(s.card.book.notes)); }
        }
        // Outside the lock: it looks at the other devices too.
        if !checked && hub.lock().card.complete { checked = true; let (me, name) = { let s = hub.lock(); (s.card.me, s.card.owner().map(|u| u.long_name.clone()).unwrap_or_default()) }; if tell.twice(me) { return Err("twice".into()) } tell.known(&name); }
        if fresh { tell.tell("fresh", Value::Null); }
        if due && drawn.elapsed() > Duration::from_millis(400) { let s = hub.lock(); if mine() && s.state != "writing" { tell.tell("card", view(&s)); } due = false; drawn = Instant::now(); }
        if !hub.lock().card.complete && begun.elapsed() > PATIENCE { return Err("no_answer".into()) }
        if !reading {
            let mut s = hub.lock();
            if !mine() { return Ok(()) }
            let p = tick(&mut s, tell);
            let often = s.range.is_some() || tell.tracking();
            if saved.elapsed() > Duration::from_secs(300) { let _ = s.card.diary.save(); saved = Instant::now(); }
            drop(s);
            if let Some(p) = p { line.send(&p)? }
            // Its own exact place comes only with the whole state. This costs nothing on the radio.
            if again.elapsed() > Duration::from_secs(if often { 60 } else { 900 }) { line.send(&pack(T::WantConfigId(number()), 0)?)?; again = Instant::now(); beat = Instant::now(); }
        }
        if beat.elapsed() > HEARTBEAT { line.send(&pack(T::Heartbeat(pb::Heartbeat { nonce: 0 }), 0)?)?; beat = Instant::now(); }
        while let Ok(o) = rx.try_recv() {
            match o {
                Order::Stop => return Ok(()),
                Order::Send(p, id) => if let Err(e) = line.send(&p) {
                    // It never left the PC; say so instead of leaving it as sent.
                    let mut s = hub.lock();
                    let me = s.card.me;
                    if s.card.book.answer(id, me, -1) { let _ = s.card.book.save(); tell.tell("talk", json!(s.card.book.notes)); }
                    return Err(e);
                },
                Order::Ask(p, id) => if let Err(e) = line.send(&p) {
                    let mut s = hub.lock();
                    if let Some(a) = s.card.asks.iter_mut().find(|a| a.id == id) { a.done = true; a.error = Some("a_no_way"); }
                    tell.tell("asks", json!(s.card.asks));
                    return Err(e);
                },
                Order::Write(v) => {
                    set("writing", None);
                    for p in v { line.send(&p)?; std::thread::sleep(Duration::from_millis(150).min(restart)); }
                    // It starts again by itself after some seconds; then everything is read anew.
                    std::thread::sleep(restart);
                    return Err("again".into());
                }
            }
        }
    }
}

/// What is due without anybody pressing: questions that nobody answers any more, and the next call of the range test.
fn tick(s: &mut Shared, tell: &dyn Tell) -> Option<Packed> {
    let t = now();
    let mut ended = false;
    let mut spots = vec![];
    for a in s.card.asks.iter_mut().filter(|a| !a.done && t >= a.time + a.patience()) {
        a.done = true; ended = true;
        if a.kind == "range" && let Some((lat, lon)) = a.at { let best = a.answers.iter().filter_map(|x| x["there"].as_f64()).fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x)))); spots.push(Spot { t: a.time, lat, lon, n: a.answers.len() as u32, best: best.map(|b| b as f32) }); }
    }
    for x in spots { s.card.diary.spot(x); }
    if ended { tell.tell("asks", json!(s.card.asks)); tell.tell("places", Value::Null); }
    let r = s.range.as_mut()?;
    if Instant::now() > r.until { s.range = None; tell.tell("range", Value::Null); return None }
    if Instant::now() < r.next || s.called.is_some_and(|c| c.elapsed() < BETWEEN) { return None }
    r.next = Instant::now() + RANGE_EVERY;
    // Without a new place the point would lie wrong; then nothing is sent either.
    let at = s.card.nodes.get(&s.card.me).and_then(|n| n.position.as_ref()).filter(|p| p.time as u64 + 300 > t && crate::card::about(p).is_none()).and_then(|p| Some((p.latitude_i?, p.longitude_i?))).filter(|p| *p != (0, 0));
    r.why = if at.is_none() { Some("no_new_place") } else { None };
    tell.tell("range", json!({"on": true, "why": r.why}));
    let (id, p) = call(s, "range", 0).ok()?;
    s.card.asks.push(Ask { id, kind: "range", time: t, at: Some(at?), ..Default::default() });
    s.called = Some(Instant::now());
    Some(p)
}
/// The packet of a question. `who` 0 is everyone who hears the card directly.
fn call(s: &Shared, kind: &'static str, who: u32) -> Result<(u32, Packed), String> {
    let me = s.card.me;
    let channel = s.card.nodes.get(&who).map_or(0, |n| n.channel.min(7));
    let mut body = vec![];
    if kind == "place" {
        // The other card writes down what it gets, so an empty question would wipe out our place there. It gets what the channel sends anyway.
        let exact = s.card.channels.get(&(channel as i32)).and_then(|c| c.settings.as_ref()).and_then(|c| c.module_settings.as_ref()).map_or(0, |m| m.position_precision);
        if let Some((a, o)) = s.card.nodes.get(&me).and_then(|n| n.position.as_ref()).and_then(|p| Some((p.latitude_i?, p.longitude_i?))).filter(|p| *p != (0, 0) && exact > 0) { body = rough(a, o, exact).encode_to_vec(); }
    }
    let id = number();
    let port = if kind == "place" { pb::PortNum::PositionApp } else { pb::PortNum::TracerouteApp };
    let p = T::Packet(pb::MeshPacket { to: if who == 0 { wire::EVERYONE } else { who }, channel, id, hop_limit: if who == 0 { 0 } else { s.card.hops() }, payload_variant: Some(mesh_packet::PayloadVariant::Decoded(pb::Data { portnum: port as i32, payload: body, want_response: true, ..Default::default() })), ..Default::default() });
    Ok((id, pack(p, me)?))
}
/// As the card itself does it: the middle of the square that the channel may know.
fn rough(a: i32, o: i32, exact: u32) -> pb::Position {
    let f = |x: i32| if exact >= 32 { x } else { ((x as u32 & (u32::MAX << (32 - exact))) as i32).wrapping_add(1 << (31 - exact)) };
    pb::Position { latitude_i: Some(f(a)), longitude_i: Some(f(o)), precision_bits: exact.min(32), ..Default::default() }
}
pub fn ask(hub: &Hub, tell: &dyn Tell, kind: &str, who: u32) -> Result<(), String> {
    let kind = match kind { "ping" => "ping", "way" => "way", "place" => "place", _ => return Err("not_allowed".into()) };
    let mut s = hub.lock();
    if s.state != "live" { return Err("not_connected".into()) }
    if !s.card.legal() { return Err("not_legal".into()) }
    if (kind == "ping") != (who == 0) { return Err("not_allowed".into()) }
    if s.range.is_some() { return Err("range_on".into()) }
    if s.called.is_some_and(|c| c.elapsed() < BETWEEN) { return Err("too_soon".into()) }
    let (id, p) = call(&s, kind, who)?;
    s.orders.as_ref().ok_or("not_connected")?.send(Order::Ask(p, id)).map_err(|_| "not_connected")?;
    s.called = Some(Instant::now());
    s.card.asks.push(Ask { id, kind, to: who, time: now(), ..Default::default() });
    if s.card.asks.len() > 60 { s.card.asks.remove(0); }
    tell.tell("asks", json!(s.card.asks));
    Ok(())
}

fn mesh(to: u32, channel: u32, port: pb::PortNum, payload: Vec<u8>, hops: u32) -> (u32, T) {
    let id = number();
    (id, T::Packet(pb::MeshPacket { to, channel, id, want_ack: true, hop_limit: hops, payload_variant: Some(mesh_packet::PayloadVariant::Decoded(pb::Data { portnum: port as i32, payload, ..Default::default() })), ..Default::default() }))
}
/// `who` 0 means everyone on the channel.
pub fn send_text(hub: &Hub, tell: &dyn Tell, channel: u32, who: u32, text: &str) -> Result<(), String> {
    let mut s = hub.lock();
    if s.state != "live" { return Err("not_connected".into()) }
    let text = text.trim();
    if text.is_empty() { return Err("empty".into()) }
    if text.len() > wire::TEXT_BYTES { return Err("too_long".into()) }
    if !s.card.legal() { return Err("not_legal".into()) }
    if who == 0 && !s.card.channels.get(&(channel as i32)).is_some_and(|c| c.role != 0) { return Err("no_channel".into()) }
    let me = s.card.me;
    // A node that was heard on another channel is reached there.
    let channel = if who == 0 { channel } else { s.card.nodes.get(&who).map_or(0, |n| n.channel.min(7)) };
    let (id, t) = mesh(if who == 0 { wire::EVERYONE } else { who }, channel, pb::PortNum::TextMessageApp, text.into(), s.card.hops());
    let p = pack(t, me)?;
    s.orders.as_ref().ok_or("not_connected")?.send(Order::Send(p, id)).map_err(|_| "not_connected")?;
    let of = s.card.tag(if who == 0 { wire::EVERYONE } else { who }, channel);
    s.card.book.add(Note { id, from: me, to: if who == 0 { wire::EVERYONE } else { who }, channel, of, text: text.into(), time: now(), mine: true, seen: true, state: "sent".into() });
    let _ = s.card.book.save();
    tell.tell("talk", json!(s.card.book.notes));
    Ok(())
}
/// Keeps a copy first; without the copy nothing is written.
fn write(hub: &Hub, tell: &dyn Tell, make: impl Fn(&Card) -> Result<(Plan, Check), String>, seen: usize) -> Result<(), String> {
    let mut s = hub.lock();
    if s.state != "live" { return Err("not_connected".into()) }
    let (p, check) = make(&s.card)?;
    if p.parts.is_empty() { return Err("nothing".into()) }
    if p.rows.len() != seen { return Err("changed_since".into()) }
    let me = s.card.me;
    let all = std::iter::once(A::BeginEditSettings(true)).chain(p.parts).chain(std::iter::once(A::CommitEditSettings(true)));
    let packed = all.map(|a| pack(mesh(me, 0, pb::PortNum::AdminApp, pb::AdminMessage { payload_variant: Some(a), ..Default::default() }.encode_to_vec(), 0).1, me)).collect::<Result<Vec<_>, _>>()?;
    edit::keep(&s.card, "before")?;
    s.orders.as_ref().ok_or("not_connected")?.send(Order::Write(packed)).map_err(|_| "not_connected")?;
    s.check = Some(check);
    s.state = "writing";
    tell.tell("card", view(&s));
    Ok(())
}
fn rows(p: Plan) -> Value { json!(p.rows.iter().map(|(k, a, b)| json!({"what": k, "before": a, "after": b})).collect::<Vec<_>>()) }

// ---- for the window

/// The card's restart after new settings.
pub const RESTART: Duration = Duration::from_secs(12);
#[tauri::command]
pub fn card(fleet: State<Fleet>) -> Value { view(&fleet.now().lock()) }
#[tauri::command]
pub fn talk_all(fleet: State<Fleet>) -> Value { json!(fleet.now().lock().card.book.notes) }
#[tauri::command(async)]
pub fn search() -> Result<Vec<ble::Found>, String> { ble::search(Duration::from_secs(8)) }
#[tauri::command]
pub fn say(app: AppHandle, channel: u32, who: u32, text: String, fleet: State<Fleet>) -> Result<(), String> { send_text(&fleet.now(), &fleet.voice(&app), channel, who, &text) }
#[tauri::command]
pub fn seen(app: AppHandle, channel: u32, who: u32, fleet: State<Fleet>) { let hub = fleet.now(); let mut s = hub.lock(); if s.card.book.seen(channel, who) { let _ = s.card.book.save(); fleet.voice(&app).tell("talk", json!(s.card.book.notes)); } }
#[tauri::command]
pub fn look_change(wish: Wish, fleet: State<Fleet>) -> Result<Value, String> { edit::plan(&fleet.now().lock().card, &wish).map(rows) }
#[tauri::command]
pub fn make_change(app: AppHandle, wish: Wish, rows: usize, fleet: State<Fleet>) -> Result<(), String> { let w = wish; write(&fleet.now(), &fleet.voice(&app), move |c| Ok((edit::plan(c, &w)?, Check::Wish(w.clone()))), rows) }
#[tauri::command]
pub fn backups() -> Vec<Value> { edit::list() }
#[tauri::command]
pub fn backup_now(fleet: State<Fleet>) -> Result<(), String> { edit::keep(&fleet.now().lock().card, "hand").map(drop) }
#[tauri::command]
pub fn backup_forget(file: String) -> Result<(), String> { edit::forget(&file) }
#[tauri::command]
pub fn look_back(file: String, fleet: State<Fleet>) -> Result<Value, String> { edit::back(&fleet.now().lock().card, &file).map(rows) }
#[tauri::command]
pub fn make_back(app: AppHandle, file: String, rows: usize, fleet: State<Fleet>) -> Result<(), String> { write(&fleet.now(), &fleet.voice(&app), move |c| Ok((edit::back(c, &file)?, Check::Copy(file.clone()))), rows) }
fn channel_plan(c: &Card, what: &channels::Do) -> Result<(Plan, Check), String> { let t = channels::target(c, what)?; Ok((Plan { rows: t.rows, parts: t.parts }, Check::Channels(t.all, t.gone))) }
#[tauri::command]
pub fn look_channels(what: channels::Do, fleet: State<Fleet>) -> Result<Value, String> { channel_plan(&fleet.now().lock().card, &what).map(|p| rows(p.0)) }
#[tauri::command]
pub fn make_channels(app: AppHandle, what: channels::Do, rows: usize, fleet: State<Fleet>) -> Result<(), String> { write(&fleet.now(), &fleet.voice(&app), move |c| channel_plan(c, &what), rows) }
/// Only when the person asks for it: the picture holds the key.
#[tauri::command]
pub fn share(index: i32, fleet: State<Fleet>) -> Result<Value, String> { channels::qr(&channels::link(&fleet.now().lock().card, index)?) }
#[tauri::command]
pub fn share_copy(index: i32, fleet: State<Fleet>) -> Result<(), String> { let l = channels::link(&fleet.now().lock().card, index)?; clipboard_win::set_clipboard_string(&l).map_err(|_| "clipboard".into()) }
#[tauri::command]
pub fn question(app: AppHandle, kind: String, who: u32, fleet: State<Fleet>) -> Result<(), String> { ask(&fleet.now(), &fleet.voice(&app), &kind, who) }
#[tauri::command]
pub fn asks(fleet: State<Fleet>) -> Value { json!(fleet.now().lock().card.asks) }
#[tauri::command]
pub fn range(app: AppHandle, on: bool, fleet: State<Fleet>) -> Result<(), String> {
    let hub = fleet.now(); let mut s = hub.lock();
    if on && s.state != "live" { return Err("not_connected".into()) }
    if on && !s.card.legal() { return Err("not_legal".into()) }
    let t = Instant::now();
    s.range = on.then(|| Range { until: t + RANGE_LONGEST, next: t, why: None });
    fleet.voice(&app).tell("range", if on { json!({"on": true}) } else { Value::Null });
    Ok(())
}
#[tauri::command]
pub fn places(fleet: State<Fleet>) -> Value { let hub = fleet.now(); let s = hub.lock(); let mut v = s.card.diary.places(); v["range"] = json!(s.range.as_ref().map(|r| json!({"on": true, "why": r.why}))); v }
#[tauri::command]
pub fn places_forget(fleet: State<Fleet>) -> Result<(), String> { fleet.now().lock().card.diary.forget_places() }
#[tauri::command]
pub fn history(hours: u64, fleet: State<Fleet>) -> Value { fleet.now().lock().card.diary.view(now().saturating_sub(hours.min(24 * 31) * 3600)) }

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Ear(Mutex<Vec<(String, Value)>>);
    impl Tell for Ear { fn tell(&self, w: &str, v: Value) { self.0.lock().unwrap().push((w.into(), v)) } }
    fn until(what: &str, f: impl Fn() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(10), "waited too long: {what}"); std::thread::sleep(Duration::from_millis(5)) } }
    fn up() -> (Hub, Arc<Ear>) {
        let (h, e) = (Hub::default(), Arc::new(Ear::default()));
        start(&h, e.clone(), Way::Demo { n: 1 }, None, Duration::from_millis(20));
        until("live", || { let s = h.lock(); s.state == "live" && s.card.book.notes.len() == 3 });
        (h, e)
    }
    #[test]
    fn connects_talks_and_stops() {
        let (h, e) = up();
        send_text(&h, &*e, 1, 0, " Γεια ").unwrap();
        send_text(&h, &*e, 0, 12, "hi").unwrap();
        until("answers", || h.lock().card.book.notes.iter().filter(|n| n.mine).map(|n| n.state.clone()).collect::<Vec<_>>() == ["heard", "got"]);
        for (c, w, t, e2) in [(1, 0, "   ", "empty"), (5, 0, "x", "no_channel"), (0, 0, &*"α".repeat(101), "too_long")] { assert_eq!(send_text(&h, &*e, c, w, t).unwrap_err(), e2) }
        {
            let p = h.pretend.lock().unwrap(); let m = p.as_ref().unwrap().m.lock().unwrap();
            assert_eq!(m.texts.len(), 2); assert_eq!(m.texts[0].to, wire::EVERYONE); assert_eq!((m.texts[1].to, m.texts[1].hop_limit, m.texts[1].want_ack), (12, 3, true));
            assert_eq!(m.commits, 0, "nothing was written");
        }
        stop(&h, &*e);
        assert_eq!(h.lock().state, "off"); assert_eq!(send_text(&h, &*e, 0, 0, "x").unwrap_err(), "not_connected");
    }
    #[test]
    fn asks_who_is_near_the_way_and_the_place() {
        let (h, e) = up();
        assert_eq!(ask(&h, &*e, "ping", 5).unwrap_err(), "not_allowed"); assert_eq!(ask(&h, &*e, "way", 0).unwrap_err(), "not_allowed");
        ask(&h, &*e, "ping", 0).unwrap();
        assert_eq!(ask(&h, &*e, "way", 13).unwrap_err(), "too_soon", "the card allows one in 30 seconds");
        until("ping", || h.lock().card.asks[0].answers.len() == 2);
        assert_eq!(h.lock().card.asks[0].answers.iter().map(|a| a["num"].as_u64().unwrap()).collect::<Vec<_>>(), [12, 11]);
        // Nobody answers for ever.
        { let mut s = h.lock(); s.card.asks[0].time -= 31; } until("end", || h.lock().card.asks[0].done);
        h.lock().called = None; ask(&h, &*e, "way", 13).unwrap(); until("way", || h.lock().card.asks[1].done);
        assert_eq!(h.lock().card.asks[1].answers[0]["there"].as_array().unwrap().len(), 3);
        h.lock().called = None; ask(&h, &*e, "place", 13).unwrap(); until("place", || h.lock().card.asks[2].done);
    }
    #[test]
    fn a_place_is_made_as_rough_as_the_channel() {
        let p = rough(350_123_456, -250_123_456, 13);
        assert!((p.latitude_i.unwrap() - 350_123_456).abs() < 1 << 19 && p.latitude_i.unwrap() != 350_123_456 && (p.longitude_i.unwrap() + 250_123_456).abs() < 1 << 19);
        assert_eq!(rough(5, 6, 32).latitude_i, Some(5));
    }
    #[test]
    fn the_range_test_marks_places_and_sends_nothing_without_one() {
        let (h, e) = up();
        { let mut s = h.lock(); let t = Instant::now(); s.range = Some(Range { until: t + RANGE_LONGEST, next: t, why: None }); }
        until("call", || h.lock().card.asks.last().is_some_and(|a| a.answers.len() == 2));
        { let mut s = h.lock(); s.card.asks[0].time -= 31; } until("spot", || h.lock().card.diary.places()["spots"][0]["n"] == 2);
        { let mut s = h.lock(); let me = s.card.me; s.card.nodes.get_mut(&me).unwrap().position.as_mut().unwrap().time = 5; s.called = None; s.range.as_mut().unwrap().next = Instant::now(); }
        until("told", || h.lock().range.as_ref().unwrap().why.is_some()); assert_eq!(h.lock().card.asks.len(), 1);
        h.lock().range.as_mut().unwrap().until = Instant::now(); until("over", || h.lock().range.is_none());
        assert!(!e.0.lock().unwrap().is_empty());
    }
    #[test]
    fn channels_are_written_checked_and_messages_follow() {
        let d = tempfile::tempdir().unwrap(); let _one = crate::settings::test_home(d.path());
        let (h, e) = up();
        let done = |n| until("written", || e.0.lock().unwrap().iter().filter(|x| x.0 == "written" && x.1["ok"] == true).count() == n);
        let add = channels::Do::Add { name: "Test".into(), own: false, exact: 0 };
        write(&h, &*e, |c| channel_plan(c, &add), 1).unwrap(); done(1);
        assert_eq!(h.lock().card.view()["channels"].as_array().unwrap().len(), 3);
        { let mut s = h.lock(); for (id, channel) in [(77776, 1), (77777, 2)] { let of = s.card.tag(wire::EVERYONE, channel); s.card.book.add(Note { id, from: 5, to: wire::EVERYONE, channel, of, ..Default::default() }); } }
        // The copy from before has other channels: what was said in "Test" must not turn up in another one.
        let old = edit::list().into_iter().find(|c| c["channels"] == 2).unwrap()["file"].as_str().unwrap().to_string();
        write(&h, &*e, |c| channel_plan(c, &channels::Do::Remove { index: 1 }), 1).unwrap(); done(2);
        let s = h.lock(); assert_eq!(s.card.view()["channels"][1]["name"], "Test"); assert_eq!(s.card.book.notes.iter().find(|n| n.id == 77777).unwrap().channel, 1);
        assert!(!s.card.book.notes.iter().any(|n| n.id == 77776), "deleted with its channel"); drop(s);
        let back = |c: &Card| Ok((edit::back(c, &old)?, Check::Copy(old.clone())));
        let rows = edit::back(&h.lock().card, &old).unwrap().rows.len();
        write(&h, &*e, back, rows).unwrap(); done(3);
        let s = h.lock(); assert_ne!(s.card.view()["channels"][1]["name"], "Test"); assert_eq!(s.card.book.notes.iter().find(|n| n.id == 77777).unwrap().channel, crate::book::GONE, "waits, in no other channel");
    }
    #[test]
    fn writes_only_after_a_copy_and_checks_the_result() {
        let d = tempfile::tempdir().unwrap(); let _one = crate::settings::test_home(d.path());
        let (h, e) = up();
        let w = Wish { long: Some("Νέο όνομα".into()), sensors: Some(false), ..Default::default() };
        assert_eq!(write(&h, &*e, |c| Ok((edit::plan(c, &w)?, Check::Wish(w.clone()))), 1).unwrap_err(), "changed_since", "the person saw another list");
        assert_eq!(write(&h, &*e, |c| Ok((edit::plan(c, &Wish::default())?, Check::Wish(w.clone()))), 0).unwrap_err(), "nothing");
        assert_eq!(h.pretend.lock().unwrap().as_ref().unwrap().m.lock().unwrap().commits, 0);
        write(&h, &*e, |c| Ok((edit::plan(c, &w)?, Check::Wish(w.clone()))), 2).unwrap();
        until("written", || e.0.lock().unwrap().iter().any(|x| x.0 == "written"));
        assert_eq!(e.0.lock().unwrap().iter().find(|x| x.0 == "written").unwrap().1, json!({"ok": true}));
        let s = h.lock(); assert_eq!(s.card.settings()["long"], "Νέο όνομα"); assert_eq!(s.card.settings()["sensors"], false); assert_eq!(s.card.settings()["sound"], true);
    }
}
