//! The messages, kept on this PC: the card itself forgets them once they were read.
use crate::settings::{home, put};
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub id: u32,
    pub from: u32,
    pub to: u32,
    /// Its place on the card now, or GONE.
    pub channel: u32,
    /// The channel itself, as `channels::tag` names it: places change, this does not. Empty for a person, and in lists from before 0.5.1.
    pub of: String,
    pub text: String,
    /// Seconds since 1970, by the PC's clock when the card has none.
    pub time: u64,
    pub mine: bool,
    pub seen: bool,
    /// Of mine: "sent", "heard" (by any other node), "got" (by the one it was for) or a problem "no_…".
    pub state: String,
}
#[derive(Default)]
pub struct Book { pub me: u32, pub notes: Vec<Note>, keep: bool }
const MOST: usize = 5000;
/// The place of messages whose channel is not on the card now. They wait for it there.
pub const GONE: u32 = 255;

impl Book {
    /// Every card has its own file. A broken one is set aside, not written over.
    pub fn open(me: u32, keep: bool) -> Self {
        let mut b = Self { me, notes: vec![], keep };
        if keep && let Ok(text) = fs::read(b.file()) {
            match serde_json::from_slice(&text) { Ok(n) => b.notes = n, Err(_) => { let _ = fs::rename(b.file(), b.file().with_extension("broken")); } }
        }
        b
    }
    fn file(&self) -> std::path::PathBuf { home().join(format!("messages-{:08x}.json", self.me)) }
    pub fn save(&self) -> Result<(), String> { if self.keep { put(&self.file(), &serde_json::to_vec(&self.notes).unwrap()) } else { Ok(()) } }
    /// False when it was here already.
    pub fn add(&mut self, n: Note) -> bool {
        if self.notes.iter().rev().take(500).any(|o| o.id == n.id && o.from == n.from && n.id != 0) { return false }
        self.notes.push(n);
        if self.notes.len() > MOST { self.notes.drain(..self.notes.len() - MOST); }
        true
    }
    /// What the mesh said about a message of mine. The best news stays.
    pub fn answer(&mut self, id: u32, by: u32, error: i32) -> bool {
        let me = self.me;
        let Some(n) = self.notes.iter_mut().rev().find(|n| n.mine && n.id == id && id != 0) else { return false };
        let s = match error { 0 if by == n.to && by != me => "got", 0 => "heard", 5 => "no_one", 9 => "no_time", 6 | 34 | 35 | 39 => "no_key", 7 => "no_room", _ => "no_way" };
        if n.state == "got" || (n.state == "heard" && s != "got") { return false }
        n.state = s.into();
        true
    }
    /// The card told its channels, place and tag: every message goes where its channel is now. True when something changed.
    pub fn settle(&mut self, now: &[(u32, String)]) -> bool {
        if now.is_empty() { return false }
        let (mut any, mut first) = (false, true);
        let old = self.file();
        for n in self.notes.iter_mut().filter(|n| n.to == u32::MAX) {
            if n.of.is_empty() {
                // From before tags: it belongs to the channel it was shown in until now. The file as it was is kept once.
                if first && self.keep { let copy = old.with_extension("before-0.5.1"); if !copy.exists() { let _ = fs::copy(&old, copy); } first = false; }
                n.of = now.iter().find(|c| c.0 == n.channel).map_or("?".into(), |c| c.1.clone()); any = true;
            }
            if now.iter().any(|c| c.0 == n.channel && c.1 == n.of) { continue }
            let to = now.iter().find(|c| c.1 == n.of).map_or(GONE, |c| c.0);
            any |= to != n.channel; n.channel = to;
        }
        any
    }
    /// Channels that the person deleted in MeshZ, with their messages.
    pub fn forget(&mut self, tags: &[String]) { self.notes.retain(|n| n.to != u32::MAX || !tags.contains(&n.of)); }
    /// Everything of one conversation was looked at. `who` 0 means the channel.
    pub fn seen(&mut self, channel: u32, who: u32) -> bool {
        let mut any = false;
        for n in self.notes.iter_mut().filter(|n| !n.seen && !n.mine && if who == 0 { n.to == u32::MAX && n.channel == channel } else { n.to != u32::MAX && n.from == who }) { n.seen = true; any = true; }
        any
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_only_get_better_and_twice_is_once() {
        let mut b = Book { me: 1, ..Default::default() };
        let n = Note { id: 9, from: 1, to: 2, mine: true, state: "sent".into(), ..Default::default() };
        assert!(b.add(n.clone()) && !b.add(n));
        assert!(b.answer(9, 1, 0)); assert_eq!(b.notes[0].state, "heard");
        assert!(!b.answer(9, 1, 5)); assert!(b.answer(9, 2, 0)); assert_eq!(b.notes[0].state, "got");
        assert!(!b.answer(9, 1, 5) && !b.answer(8, 1, 0) && !b.answer(0, 1, 0));
    }
    #[test]
    fn messages_follow_their_channel() {
        let mut b = Book { me: 1, ..Default::default() };
        for (id, to, channel) in [(1, u32::MAX, 0), (2, u32::MAX, 1), (3, u32::MAX, 2), (4, 1, 1), (5, u32::MAX, 6)] { b.add(Note { id, from: 5, to, channel, ..Default::default() }); }
        let now = |l: &[(u32, &str)]| l.iter().map(|x| (x.0, x.1.to_string())).collect::<Vec<_>>();
        let at = |b: &Book| b.notes.iter().map(|n| (n.id, n.channel)).collect::<Vec<_>>();
        assert!(b.settle(&now(&[(0, "main"), (1, "a"), (2, "b")])) && !b.settle(&now(&[(0, "main"), (1, "a"), (2, "b")])));
        assert_eq!(at(&b), [(1, 0), (2, 1), (3, 2), (4, 1), (5, GONE)], "nothing moves on the first look, and nothing is lost");
        // A copy is put back that has "b" first and a new one in the place of the other.
        b.settle(&now(&[(0, "main"), (1, "b"), (2, "new")]));
        assert_eq!(at(&b), [(1, 0), (2, GONE), (3, 1), (4, 1), (5, GONE)], "not in the new one");
        assert!(!b.settle(&[]), "a card that told nothing");
        b.settle(&now(&[(0, "main"), (1, "a"), (2, "b"), (6, "other")]));
        assert_eq!(at(&b), [(1, 0), (2, 1), (3, 2), (4, 1), (5, GONE)], "it is back");
        b.forget(&["a".into()]);
        assert_eq!(at(&b), [(1, 0), (3, 2), (4, 1), (5, GONE)]);
    }
    #[test]
    fn the_list_from_before_is_kept_as_it_was() {
        let d = tempfile::tempdir().unwrap(); let _one = crate::settings::test_home(d.path());
        let old = br#"[{"id":1,"from":5,"to":4294967295,"channel":1,"text":"x","time":9,"mine":false,"seen":true,"state":""}]"#;
        fs::write(d.path().join("messages-00000001.json"), old).unwrap();
        let mut b = Book::open(1, true);
        assert!(b.settle(&[(0, "main".into()), (1, "a".into())]));
        b.save().unwrap();
        assert_eq!(fs::read(d.path().join("messages-00000001.before-0.5.1")).unwrap(), old);
        let b = Book::open(1, true); assert_eq!((b.notes[0].of.as_str(), b.notes[0].channel, b.notes[0].text.as_str()), ("a", 1, "x"));
    }
    #[test]
    fn a_conversation_is_seen_by_itself() {
        let mut b = Book { me: 1, ..Default::default() };
        for (id, to, channel) in [(1, u32::MAX, 0), (2, u32::MAX, 1), (3, 1, 0)] { b.add(Note { id, from: 5, to, channel, ..Default::default() }); }
        assert!(b.seen(0, 0)); assert_eq!(b.notes.iter().map(|n| n.seen).collect::<Vec<_>>(), [true, false, false]);
        assert!(b.seen(0, 5)); assert_eq!(b.notes.iter().map(|n| n.seen).collect::<Vec<_>>(), [true, false, true]);
        assert!(!b.seen(0, 5));
    }
}
