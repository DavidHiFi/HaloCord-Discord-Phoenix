//! Home Typing's list of who is typing in your DMs, kept apart so it tests without the host.

use std::collections::HashMap;

/// Discord shows typing for ten seconds after each start.
pub const TYPING_MS: u64 = 10_000;

#[derive(Default)]
pub struct Typing {
   /// (person, DM channel, until when), oldest start first.
   now:   Vec<(u64, u64, u64)>,
   names: HashMap<u64, String>,
}

impl Typing {
   pub fn name(&mut self, user: u64, name: String) {
      if !name.is_empty() {
         self.names.insert(user, name);
      }
   }

   /// A typing start in a DM; true when the list changed.
   pub fn start(&mut self, user: u64, channel: u64, at: u64) -> bool {
      self.now.retain(|(who, place, _)| (*who, *place) != (user, channel));
      self.now.push((user, channel, at + TYPING_MS));
      true
   }

   /// A message from `user` in `channel` ends their typing there; true when the list changed.
   pub fn stop(&mut self, user: u64, channel: u64) -> bool {
      let before = self.now.len();
      self.now.retain(|(who, place, _)| (*who, *place) != (user, channel));
      self.now.len() != before
   }

   /// Drops typing that ran out; true when the list changed.
   pub fn expire(&mut self, at: u64) -> bool {
      let before = self.now.len();
      self.now.retain(|(.., until)| *until > at);
      self.now.len() != before
   }

   pub fn clear(&mut self) {
      self.now.clear();
   }

   #[must_use]
   pub fn any(&self) -> bool {
      !self.now.is_empty()
   }

   /// How many different people are typing.
   #[must_use]
   pub fn people(&self) -> usize {
      let mut seen: Vec<u64> = self.now.iter().map(|(who, ..)| *who).collect();
      seen.sort_unstable();
      seen.dedup();
      seen.len()
   }

   /// The button's words: the typer's name, or how many people type when several do.
   /// None when nobody types.
   #[must_use]
   pub fn label(&self, names: bool) -> Option<String> {
      let (user, ..) = self.now.last()?;
      let count = self.people();
      Some(match (count, names) {
         (1, true) => self.names.get(user).cloned().unwrap_or_else(|| "Someone".to_owned()),
         (1, false) => "1".to_owned(),
         _ => count.to_string(),
      })
   }

   /// The DM the button opens: where someone started typing most recently.
   #[must_use]
   pub fn target(&self) -> Option<u64> {
      self.now.last().map(|(_, channel, _)| *channel)
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn one_typer_shows_their_name() {
      let mut typing = Typing::default();
      typing.name(1, "Ada".into());
      assert!(typing.start(1, 10, 0));
      assert_eq!(typing.label(true).as_deref(), Some("Ada"));
      assert_eq!(typing.label(false).as_deref(), Some("1"));
      assert_eq!(typing.target(), Some(10));
   }

   #[test]
   fn unknown_names_fall_back() {
      let mut typing = Typing::default();
      typing.name(1, String::new());
      typing.start(1, 10, 0);
      assert_eq!(typing.label(true).as_deref(), Some("Someone"));
   }

   #[test]
   fn several_typers_show_a_count() {
      let mut typing = Typing::default();
      typing.name(1, "Ada".into());
      typing.start(1, 10, 0);
      typing.start(2, 20, 0);
      typing.start(2, 30, 0);
      assert_eq!(typing.people(), 2);
      assert_eq!(typing.label(true).as_deref(), Some("2"));
      assert_eq!(typing.target(), Some(30));
   }

   #[test]
   fn typing_runs_out_ten_seconds_after_the_last_start() {
      let mut typing = Typing::default();
      typing.start(1, 10, 0);
      typing.start(1, 10, 5000);
      assert!(!typing.expire(TYPING_MS));
      assert!(typing.any());
      assert!(typing.expire(5000 + TYPING_MS));
      assert!(!typing.any());
      assert_eq!(typing.label(true), None);
   }

   #[test]
   fn a_message_ends_typing_in_that_dm_only() {
      let mut typing = Typing::default();
      typing.start(1, 10, 0);
      typing.start(1, 20, 0);
      assert!(!typing.stop(2, 10));
      assert!(typing.stop(1, 10));
      assert_eq!(typing.target(), Some(20));
      assert!(typing.stop(1, 20));
      assert!(!typing.any());
   }

   #[test]
   fn clear_forgets_everyone() {
      let mut typing = Typing::default();
      typing.start(1, 10, 0);
      typing.clear();
      assert!(!typing.any());
      assert_eq!(typing.target(), None);
   }
}
