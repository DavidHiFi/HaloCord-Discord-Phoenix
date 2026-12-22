//! Who is typing to you in your messages, and what the button under Home shows.

use std::collections::HashMap;

/// People typing in your DMs and group chats, by chat.
#[derive(Default)]
pub struct Typers {
   /// Chat to (person, when typing was last seen, when it runs out).
   chats: HashMap<u64, (u64, u64, u64)>,
}

impl Typers {
   /// `user` started typing in `chat` at `now`; it shows for `keep_ms`.
   pub fn start(&mut self, chat: u64, user: u64, now: u64, keep_ms: u64) {
      self.chats.insert(chat, (user, now, now.saturating_add(keep_ms)));
   }

   /// `user` sent their message in `chat`, so they stopped typing there.
   pub fn stop(&mut self, chat: u64, user: u64) {
      if self.chats.get(&chat).is_some_and(|(typer, ..)| *typer == user) {
         self.chats.remove(&chat);
      }
   }

   /// Drops typing that ran out by `now`.
   pub fn expire(&mut self, now: u64) {
      self.chats.retain(|_, (.., until)| *until > now);
   }

   pub fn clear(&mut self) {
      self.chats.clear();
   }

   /// What the button shows now, or none for no button.
   #[must_use]
   pub fn shown(&self, count: bool) -> Option<Shown> {
      let (chat, _) = self.chats.iter().map(|(chat, (_, seen, _))| (*chat, *seen)).max_by_key(|(chat, seen)| (*seen, *chat))?;
      let label = if count && self.chats.len() > 1 { self.chats.len().to_string() } else { String::new() };
      Some(Shown { chat, label })
   }
}

/// The button: the chat a click opens (the latest to start typing) and its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
   pub chat:  u64,
   pub label: String,
}

/// The keep setting in milliseconds, 3 to 30 seconds. Discord sends typing again about every
/// 8 seconds while someone keeps typing.
#[must_use]
pub fn keep_ms(seconds: f64) -> u64 {
   if seconds.is_finite() { (seconds.clamp(3.0, 30.0) * 1000.0) as u64 } else { 10_000 }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn nobody_typing_shows_no_button() {
      let typers = Typers::default();
      assert_eq!(typers.shown(true), None);
   }

   #[test]
   fn the_latest_chat_is_opened_and_the_count_shown() {
      let mut typers = Typers::default();
      typers.start(10, 1, 1_000, 10_000);
      assert_eq!(typers.shown(true), Some(Shown { chat: 10, label: String::new() }));
      typers.start(20, 2, 2_000, 10_000);
      assert_eq!(typers.shown(true), Some(Shown { chat: 20, label: "2".to_owned() }));
      assert_eq!(typers.shown(false), Some(Shown { chat: 20, label: String::new() }));
   }

   #[test]
   fn typing_runs_out_or_ends_with_the_message() {
      let mut typers = Typers::default();
      typers.start(10, 1, 1_000, 10_000);
      typers.start(20, 2, 2_000, 10_000);
      typers.stop(20, 3);
      assert_eq!(typers.shown(true).map(|shown| shown.chat), Some(20));
      typers.stop(20, 2);
      assert_eq!(typers.shown(true).map(|shown| shown.chat), Some(10));
      typers.expire(11_000);
      assert_eq!(typers.shown(true), None);
   }

   #[test]
   fn the_keep_setting_stays_in_range() {
      assert_eq!(keep_ms(10.0), 10_000);
      assert_eq!(keep_ms(0.0), 3_000);
      assert_eq!(keep_ms(99.0), 30_000);
      assert_eq!(keep_ms(f64::NAN), 10_000);
   }
}
