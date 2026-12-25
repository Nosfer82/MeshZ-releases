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
    pub channel: u32,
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
    /// Channels got other places: `to[old]` is the new one, or none when it was deleted, with its messages.
    pub fn move_channels(&mut self, to: &[Option<u32>; 8]) {
        self.notes.retain_mut(|n| n.to != u32::MAX || match to.get(n.channel as usize) { Some(Some(c)) => { n.channel = *c; true } Some(None) => false, None => true });
    }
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
        for (id, to, channel) in [(1, u32::MAX, 0), (2, u32::MAX, 1), (3, u32::MAX, 2), (4, 1, 1)] { b.add(Note { id, from: 5, to, channel, ..Default::default() }); }
        b.move_channels(&[Some(0), None, Some(1), None, None, None, None, None]);
        assert_eq!(b.notes.iter().map(|n| (n.id, n.channel)).collect::<Vec<_>>(), [(1, 0), (3, 1), (4, 1)]);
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
