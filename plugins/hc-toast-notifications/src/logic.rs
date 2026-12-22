//! Which new messages get a banner and what it says, with no Sunbird calls,
//! so it tests on the host.

use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
   Dm,
   Group,
   Server,
}

impl Place {
   /// From a message's `channel_type`, or the guild id when that is missing.
   #[must_use]
   pub fn of(channel_type: Option<u64>, guild: Option<u64>) -> Self {
      match (channel_type, guild) {
         (Some(1), _) => Self::Dm,
         (Some(3), _) => Self::Group,
         (_, Some(_)) => Self::Server,
         (None, None) => Self::Dm,
         (Some(_), None) => Self::Group,
      }
   }
}

pub struct Rules {
   pub direct_messages: bool,
   pub group_messages:  bool,
   pub friends:         bool,
   pub respect_dnd:     bool,
   pub ignore_users:    HashSet<u64>,
   pub notify_for:      HashSet<u64>,
}

pub struct Seen {
   pub me:      u64,
   pub author:  u64,
   pub channel: u64,
   pub open:    Option<u64>,
   pub place:   Place,
   pub friend:  bool,
   pub dnd:     bool,
}

/// Whether the message gets a banner, in the original's order: your own
/// messages, the open channel, ignored users and Do Not Disturb first, then
/// DMs and group DMs by their switches, and server messages only from the
/// channel list or from friends.
#[must_use]
pub fn wanted(seen: &Seen, rules: &Rules) -> bool {
   if seen.author == seen.me
      || seen.open == Some(seen.channel)
      || rules.ignore_users.contains(&seen.author)
      || (rules.respect_dnd && seen.dnd)
   {
      return false;
   }
   match seen.place {
      Place::Dm => rules.direct_messages,
      Place::Group => rules.group_messages,
      Place::Server => rules.notify_for.contains(&seen.channel) || (rules.friends && seen.friend),
   }
}

/// Ids in a comma separated list, keeping only ones shaped like snowflakes.
#[must_use]
pub fn ids(list: &str) -> HashSet<u64> {
   list.split(',')
      .map(str::trim)
      .filter(|item| (17..=20).contains(&item.len()))
      .filter_map(|item| item.parse().ok())
      .collect()
}

/// The banner text: the message cut to `limit` characters, or a word about
/// its files when it has no text.
#[must_use]
pub fn preview(content: &str, files: usize, limit: usize) -> String {
   let text = content.trim();
   if text.is_empty() {
      return match files {
         0 => "Sent a message".to_owned(),
         1 => "Sent a file".to_owned(),
         n => format!("Sent {n} files"),
      };
   }
   let mut chars = text.chars();
   let cut: String = chars.by_ref().take(limit.max(1)).collect();
   if chars.next().is_some() { format!("{}…", cut.trim_end()) } else { cut }
}

#[cfg(test)]
mod tests {
   use super::*;

   const FRIEND: u64 = 222_222_222_222_222_222;
   const IGNORED: u64 = 555_555_555_555_555_555;
   const LISTED: u64 = 777_777_777_777_777_777;

   fn rules() -> Rules {
      Rules {
         direct_messages: true,
         group_messages:  false,
         friends:         true,
         respect_dnd:     true,
         ignore_users:    ids(&format!("{IGNORED}, 6")),
         notify_for:      ids(&LISTED.to_string()),
      }
   }

   fn seen(author: u64, place: Place) -> Seen {
      Seen {
         me: 1,
         author,
         channel: 10,
         open: None,
         place,
         friend: false,
         dnd: false,
      }
   }

   #[test]
   fn places() {
      assert_eq!(Place::of(Some(1), None), Place::Dm);
      assert_eq!(Place::of(Some(3), None), Place::Group);
      assert_eq!(Place::of(Some(0), Some(9)), Place::Server);
      assert_eq!(Place::of(None, Some(9)), Place::Server);
   }

   #[test]
   fn filters() {
      let rules = rules();
      assert!(wanted(&seen(FRIEND, Place::Dm), &rules));
      assert!(!wanted(&seen(1, Place::Dm), &rules));
      assert!(!wanted(&seen(IGNORED, Place::Dm), &rules));
      assert!(!wanted(&seen(FRIEND, Place::Group), &rules));
      assert!(!wanted(&seen(FRIEND, Place::Server), &rules));
      let mut friend = seen(FRIEND, Place::Server);
      friend.friend = true;
      assert!(wanted(&friend, &rules));
      let mut listed = seen(FRIEND, Place::Server);
      listed.channel = LISTED;
      assert!(wanted(&listed, &rules));
      let mut open = seen(FRIEND, Place::Dm);
      open.open = Some(10);
      assert!(!wanted(&open, &rules));
      let mut dnd = seen(FRIEND, Place::Dm);
      dnd.dnd = true;
      assert!(!wanted(&dnd, &rules));
   }

   #[test]
   fn id_lists() {
      assert_eq!(ids("6, x, 123456789012345678"), HashSet::from([123_456_789_012_345_678]));
   }

   #[test]
   fn previews() {
      assert_eq!(preview("hello", 0, 10), "hello");
      assert_eq!(preview("hello world", 0, 5), "hello…");
      assert_eq!(preview("  ", 2, 5), "Sent 2 files");
      assert_eq!(preview("", 0, 5), "Sent a message");
   }
}
