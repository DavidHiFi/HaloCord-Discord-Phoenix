//! Who's Watching's viewer list, kept apart so it tests without the host.

/// The user a stream key belongs to. Keys are `guild:<guild>:<channel>:<user>`, or
/// `call:<channel>:<user>` in a direct message call.
#[must_use]
pub fn stream_owner(key: &str) -> Option<u64> {
   let parts: Vec<&str> = key.split(':').collect();
   match parts.as_slice() {
      ["guild", _, _, user] | ["call", _, user] => user.parse().ok(),
      _ => None,
   }
}

/// Who started and who stopped watching since the last list.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Change {
   pub joined: Vec<u64>,
   pub left:   Vec<u64>,
}

/// The user's own stream and who watches it.
#[derive(Debug, Default)]
pub struct Watchers {
   key:     Option<String>,
   viewers: Vec<u64>,
}

impl Watchers {
   /// A stream event for `key` listing `viewers`, or without a list, which keeps the known one.
   /// Gives back who joined and left, or `None` when it is someone else's stream. The first list
   /// of a stream only sets who is there, since a stream that was running before the plugin
   /// started would otherwise announce everyone.
   pub fn update(&mut self, key: &str, viewers: Option<&[u64]>, me: u64) -> Option<Change> {
      if me == 0 || stream_owner(key) != Some(me) {
         return None;
      }
      let same = self.key.as_deref() == Some(key);
      let Some(viewers) = viewers else {
         if !same {
            self.key = Some(key.to_owned());
            self.viewers.clear();
         }
         return Some(Change::default());
      };
      let mut next = Vec::new();
      for user in viewers {
         if *user != me && *user != 0 && !next.contains(user) {
            next.push(*user);
         }
      }
      let change = if same {
         Change {
            joined: next.iter().filter(|user| !self.viewers.contains(user)).copied().collect(),
            left:   self.viewers.iter().filter(|user| !next.contains(user)).copied().collect(),
         }
      } else {
         Change::default()
      };
      self.key = Some(key.to_owned());
      self.viewers = next;
      Some(change)
   }

   /// A stream that ended. True when it was the user's own.
   pub fn end(&mut self, key: &str) -> bool {
      if self.key.as_deref() == Some(key) {
         self.key = None;
         self.viewers.clear();
         true
      } else {
         false
      }
   }

   pub fn clear(&mut self) {
      self.key = None;
      self.viewers.clear();
   }

   #[must_use]
   pub const fn streaming(&self) -> bool {
      self.key.is_some()
   }

   /// Viewers in the order they started watching.
   #[must_use]
   pub fn viewers(&self) -> &[u64] {
      &self.viewers
   }
}

/// `names` joined for one line, naming at most `most` and counting the rest.
#[must_use]
pub fn names_line(names: &[String], most: usize) -> String {
   let most = most.max(1);
   if names.len() <= most {
      return names.join(", ");
   }
   let rest = names.len() - most;
   format!("{} and {rest} more", names[..most].join(", "))
}

/// The panel's title and subtitle while the user streams.
#[must_use]
pub fn panel(names: &[String], most: usize) -> (String, String) {
   match names.len() {
      0 => ("Nobody is watching your stream".to_owned(), "Waiting for viewers".to_owned()),
      1 => ("1 person is watching your stream".to_owned(), names_line(names, most)),
      count => (format!("{count} people are watching your stream"), names_line(names, most)),
   }
}

/// What `/watching` answers.
#[must_use]
pub fn reply(streaming: bool, names: &[String]) -> String {
   if !streaming {
      return "You're not streaming, or your stream started before this plugin was turned on and \
              Discord hasn't updated it since"
         .to_owned();
   }
   match names.len() {
      0 => "Nobody is watching your stream right now".to_owned(),
      count => format!("Watching your stream ({count}): {}", names.join(", ")),
   }
}

const CDN: &str = "https://cdn.discordapp.com";

/// The picture Discord shows for `user`, as its viewer row does at 80 pixels: the server picture
/// set in `guild` (`member_hash`), else the account's (`user_hash`), else the default one the id
/// picks.
#[must_use]
pub fn avatar_url(user: u64, guild: Option<u64>, user_hash: Option<&str>, member_hash: Option<&str>) -> String {
   fn usable(hash: Option<&str>) -> Option<&str> {
      hash.filter(|hash| !hash.is_empty() && hash.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'))
   }
   if let (Some(guild), Some(hash)) = (guild, usable(member_hash)) {
      return format!("{CDN}/guilds/{guild}/users/{user}/avatars/{hash}.png?size=80");
   }
   if let Some(hash) = usable(user_hash) {
      return format!("{CDN}/avatars/{user}/{hash}.png?size=80");
   }
   format!("{CDN}/embed/avatars/{}.png", (user >> 22) % 6)
}

#[cfg(test)]
mod tests {
   use super::*;

   const ME: u64 = 7;

   fn names(list: &[&str]) -> Vec<String> {
      list.iter().map(|name| (*name).to_owned()).collect()
   }

   #[test]
   fn owners() {
      assert_eq!(stream_owner("guild:3:10:7"), Some(7));
      assert_eq!(stream_owner("call:10:7"), Some(7));
      assert_eq!(stream_owner("guild:3:10"), None);
      assert_eq!(stream_owner("call:10:x"), None);
      assert_eq!(stream_owner(""), None);
   }

   #[test]
   fn others_streams_are_ignored() {
      let mut watchers = Watchers::default();
      assert_eq!(watchers.update("guild:3:10:8", Some(&[1, 2]), ME), None);
      assert!(!watchers.streaming());
      assert_eq!(watchers.update("guild:3:10:7", Some(&[1]), 0), None);
   }

   #[test]
   fn first_list_is_quiet() {
      let mut watchers = Watchers::default();
      assert_eq!(watchers.update("guild:3:10:7", Some(&[1, 2]), ME), Some(Change::default()));
      assert_eq!(watchers.viewers(), &[1, 2]);
      assert!(watchers.streaming());
   }

   #[test]
   fn joins_and_leaves() {
      let mut watchers = Watchers::default();
      watchers.update("call:10:7", Some(&[]), ME);
      assert_eq!(
         watchers.update("call:10:7", Some(&[1, 2]), ME),
         Some(Change { joined: vec![1, 2], left: vec![] })
      );
      assert_eq!(
         watchers.update("call:10:7", Some(&[2, 3]), ME),
         Some(Change { joined: vec![3], left: vec![1] })
      );
      assert_eq!(watchers.viewers(), &[2, 3]);
   }

   #[test]
   fn me_zero_and_repeats_dropped() {
      let mut watchers = Watchers::default();
      watchers.update("call:10:7", Some(&[]), ME);
      let change = watchers.update("call:10:7", Some(&[7, 0, 4, 4]), ME);
      assert_eq!(change, Some(Change { joined: vec![4], left: vec![] }));
      assert_eq!(watchers.viewers(), &[4]);
   }

   #[test]
   fn new_stream_starts_quiet() {
      let mut watchers = Watchers::default();
      watchers.update("guild:3:10:7", Some(&[1]), ME);
      assert_eq!(watchers.update("guild:3:11:7", Some(&[2]), ME), Some(Change::default()));
      assert_eq!(watchers.viewers(), &[2]);
   }

   #[test]
   fn no_list_keeps_viewers() {
      let mut watchers = Watchers::default();
      assert_eq!(watchers.update("call:10:7", None, ME), Some(Change::default()));
      assert!(watchers.streaming());
      watchers.update("call:10:7", Some(&[1]), ME);
      assert_eq!(watchers.update("call:10:7", None, ME), Some(Change::default()));
      assert_eq!(watchers.viewers(), &[1]);
   }

   #[test]
   fn ending() {
      let mut watchers = Watchers::default();
      watchers.update("guild:3:10:7", Some(&[1]), ME);
      assert!(!watchers.end("guild:3:10:8"));
      assert!(watchers.streaming());
      assert!(watchers.end("guild:3:10:7"));
      assert!(!watchers.streaming());
      assert!(watchers.viewers().is_empty());
   }

   #[test]
   fn lines() {
      assert_eq!(names_line(&names(&["A"]), 3), "A");
      assert_eq!(names_line(&names(&["A", "B", "C"]), 3), "A, B, C");
      assert_eq!(names_line(&names(&["A", "B", "C", "D"]), 2), "A, B and 2 more");
      assert_eq!(names_line(&names(&["A", "B"]), 0), "A and 1 more");
   }

   #[test]
   fn panels() {
      assert_eq!(panel(&[], 3).0, "Nobody is watching your stream");
      let one = panel(&names(&["A"]), 3);
      assert_eq!(one, ("1 person is watching your stream".to_owned(), "A".to_owned()));
      assert_eq!(panel(&names(&["A", "B"]), 3).0, "2 people are watching your stream");
   }

   #[test]
   fn avatars() {
      let user = 80_351_110_224_678_912;
      assert_eq!(
         avatar_url(user, Some(5), Some("abc"), Some("a_def")),
         "https://cdn.discordapp.com/guilds/5/users/80351110224678912/avatars/a_def.png?size=80"
      );
      assert_eq!(
         avatar_url(user, None, Some("abc"), Some("def")),
         "https://cdn.discordapp.com/avatars/80351110224678912/abc.png?size=80"
      );
      assert_eq!(
         avatar_url(user, Some(5), Some(""), None),
         format!("https://cdn.discordapp.com/embed/avatars/{}.png", (user >> 22) % 6)
      );
      assert!(avatar_url(user, None, Some("../x"), None).contains("/embed/avatars/"));
   }

   #[test]
   fn replies() {
      assert!(reply(false, &[]).starts_with("You're not streaming"));
      assert_eq!(reply(true, &[]), "Nobody is watching your stream right now");
      assert_eq!(reply(true, &names(&["A", "B"])), "Watching your stream (2): A, B");
   }
}
