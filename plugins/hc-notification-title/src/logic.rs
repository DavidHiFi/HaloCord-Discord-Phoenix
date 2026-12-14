//! Picks the message a notification is about and words its title.

use std::collections::VecDeque;

/// How many messages are remembered. A notification follows its message at
/// once, so a busy account needs only a short list.
const KEPT: usize = 64;

/// How long after a message a notification can still be about it.
const FRESH_MS: u64 = 15_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
   pub id:      u64,
   pub channel: u64,
   pub guild:   Option<u64>,
   /// The author's name where it was sent, then their other names.
   pub names:   Vec<String>,
   /// Who the message replies to.
   pub replied: Option<String>,
   pub content: String,
   /// When it arrived, in milliseconds.
   pub at:      u64,
}

/// Where a message was sent, as far as the title shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
   pub channel: String,
   /// The channel a thread belongs to.
   pub parent:  Option<String>,
   pub server:  Option<String>,
}

#[derive(Default)]
pub struct Recent(VecDeque<Message>);

impl Recent {
   pub fn push(&mut self, message: Message) {
      if self.0.len() == KEPT {
         self.0.pop_front();
      }
      self.0.push_back(message);
   }

   /// The message a notification with `title`, `body` and `ids` is about. It
   /// has to show the author's name or the message's words, so a call or a
   /// notification with its text hidden keeps Discord's title.
   pub fn find(&self, title: &str, body: &str, ids: &[u64], now: u64) -> Option<&Message> {
      let shown = || {
         self.0.iter().rev().filter(|message| {
            now.saturating_sub(message.at) <= FRESH_MS
               && (message.named_in(title) || message.said_in(body))
         })
      };
      shown()
         .find(|message| ids.contains(&message.id))
         .or_else(|| {
            shown().find(|message| ids.contains(&message.channel) && message.said_in(body))
         })
         .or_else(|| shown().find(|message| message.named_in(title) && message.said_in(body)))
   }
}

impl Message {
   fn named_in(&self, title: &str) -> bool {
      self.names.iter().any(|name| title.contains(name.as_str()))
   }

   /// Whether `body` shows this message. Discord turns mentions, emojis and
   /// formatting into other text, so only the plain words at its start count.
   fn said_in(&self, body: &str) -> bool {
      let mut words = self
         .content
         .split_whitespace()
         .filter(|word| word.chars().all(char::is_alphanumeric))
         .take(4)
         .peekable();
      words.peek().is_some() && words.all(|word| body.contains(word))
   }
}

/// The title for `message`. `place` is `None` in a DM, where `title` is the
/// name Discord shows for the person, such as a friend nickname.
pub fn title(title: &str, message: &Message, place: Option<&Place>) -> Option<String> {
   let name = match place {
      None if !title.trim().is_empty() => title,
      _ => message.names.first()?,
   };
   let mut line = name.to_owned();
   if let Some(replied) = &message.replied {
      line.push_str(" replied to ");
      line.push_str(replied);
   }
   if let Some(place) = place.and_then(Place::text) {
      line.push_str("\n(");
      line.push_str(&place);
      line.push(')');
   }
   Some(line)
}

impl Place {
   fn text(&self) -> Option<String> {
      let channel = match (&self.parent, &self.server) {
         (Some(parent), _) => format!("{} in #{parent}", self.channel),
         (None, Some(_)) => format!("#{}", self.channel),
         (None, None) => self.channel.clone(),
      };
      match &self.server {
         _ if self.channel.is_empty() => None,
         Some(server) => Some(format!("{channel}, {server}")),
         None => Some(channel),
      }
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   fn message(id: u64, channel: u64, name: &str, content: &str) -> Message {
      Message {
         id,
         channel,
         names: vec![name.to_owned()],
         content: content.to_owned(),
         at: 1_000,
         ..Message::default()
      }
   }

   fn recent() -> Recent {
      let mut recent = Recent::default();
      recent.push(message(1, 10, "Ann", "hello there"));
      recent.push(message(2, 10, "Ben", "hello there"));
      recent.push(message(3, 20, "Ann", "see you <@5> later"));
      recent
   }

   fn found(title: &str, body: &str, ids: &[u64], now: u64) -> Option<u64> {
      recent().find(title, body, ids, now).map(|message| message.id)
   }

   #[test]
   fn the_message_id_wins() {
      assert_eq!(found("Ann", "hello there", &[10, 1], 1_500), Some(1));
   }

   #[test]
   fn a_channel_needs_the_same_words() {
      assert_eq!(found("Nickname", "see you @Cat later", &[20], 1_500), Some(3));
      assert_eq!(found("Ann", "Incoming call", &[20], 1_500), None);
   }

   #[test]
   fn without_ids_the_name_and_the_words_both_count() {
      assert_eq!(found("Ann (#general)", "hello there", &[], 1_500), Some(1));
      assert_eq!(found("Someone", "hello there", &[], 1_500), None);
      assert_eq!(found("Ann", "something else", &[], 1_500), None);
   }

   #[test]
   fn hidden_text_stays_hidden() {
      assert_eq!(found("Discord", "New message", &[3], 1_500), None);
   }

   #[test]
   fn old_messages_do_not_count() {
      assert_eq!(found("Ann", "hello there", &[1], 60_000), None);
   }

   #[test]
   fn only_the_last_messages_are_kept() {
      let mut recent = Recent::default();
      for id in 0..100 {
         recent.push(message(id, 1, "Ann", "hi"));
      }
      assert_eq!(recent.0.len(), KEPT);
      assert!(recent.find("Ann", "hi", &[35], 1_000).is_some_and(|message| message.id == 99));
      assert!(recent.find("Ann", "hi", &[36], 1_000).is_some_and(|message| message.id == 36));
   }

   fn place(channel: &str, parent: Option<&str>, server: Option<&str>) -> Place {
      Place {
         channel: channel.to_owned(),
         parent:  parent.map(str::to_owned),
         server:  server.map(str::to_owned),
      }
   }

   #[test]
   fn titles() {
      let mut ann = message(1, 10, "Ann", "hi");
      let of = |ann: &Message, place: Option<Place>| title("Annie", ann, place.as_ref()).unwrap();
      assert_eq!(of(&ann, None), "Annie");
      assert_eq!(
         of(&ann, Some(place("general", None, Some("Birds")))),
         "Ann\n(#general, Birds)"
      );
      assert_eq!(
         of(&ann, Some(place("Nests", Some("general"), Some("Birds")))),
         "Ann\n(Nests in #general, Birds)"
      );
      assert_eq!(of(&ann, Some(place("Trip", None, None))), "Ann\n(Trip)");
      assert_eq!(of(&ann, Some(place("", None, None))), "Ann");
      ann.replied = Some("you".to_owned());
      assert_eq!(
         of(&ann, Some(place("general", None, Some("Birds")))),
         "Ann replied to you\n(#general, Birds)"
      );
      assert_eq!(of(&ann, None), "Annie replied to you");
   }
}
