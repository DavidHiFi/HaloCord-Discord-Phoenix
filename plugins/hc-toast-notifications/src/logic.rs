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
   pub const fn of(channel_type: Option<u64>, guild: Option<u64>) -> Self {
      match (channel_type, guild) {
         (Some(1), _) => Self::Dm,
         (Some(3), _) => Self::Group,
         (_, Some(_)) => Self::Server,
         (None, None) => Self::Dm,
         (Some(_), None) => Self::Group,
      }
   }
}

/// How much of a channel you asked Discord to tell you about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
   All,
   Mentions,
   Nothing,
}

impl Level {
   /// From your saved setting for the channel, then for its server. `server` is
   /// `None` when you have no saved settings there, which Discord's own list
   /// also leaves silent.
   #[must_use]
   pub const fn of(channel: Option<i64>, server: Option<i64>) -> Self {
      let Some(server) = server else {
         return Self::Nothing;
      };
      match channel {
         Some(0) => Self::All,
         Some(1) => Self::Mentions,
         Some(2) => Self::Nothing,
         // 3 means "as the server".
         _ => {
            match server {
               0 => Self::All,
               2 => Self::Nothing,
               _ => Self::Mentions,
            }
         },
      }
   }
}

pub struct Rules {
   pub dms:            bool,
   pub groups:         bool,
   pub ignore_bots:    bool,
   pub ignored_users:  HashSet<u64>,
   pub always_channel: HashSet<u64>,
}

pub struct Seen {
   pub me:      u64,
   pub author:  u64,
   pub channel: u64,
   pub place:   Place,
   pub bot:     bool,
   /// Whether you are reading this channel now.
   pub open:    bool,
}

/// What a message still needs before it gets a banner.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
   Skip,
   Show,
   /// Show unless its DM or group is muted.
   UnlessMuted,
   /// Show for a friend when friends are on, else as your notification
   /// settings for the server say.
   AsServer,
}

/// What to do with a message, before anything is looked up.
#[must_use]
pub fn verdict(seen: &Seen, rules: &Rules) -> Verdict {
   if seen.author == seen.me || seen.open || rules.ignored_users.contains(&seen.author) {
      return Verdict::Skip;
   }
   if rules.always_channel.contains(&seen.channel) {
      return Verdict::Show;
   }
   if seen.bot && rules.ignore_bots {
      return Verdict::Skip;
   }
   match seen.place {
      Place::Dm if rules.dms => Verdict::UnlessMuted,
      Place::Group if rules.groups => Verdict::UnlessMuted,
      Place::Server => Verdict::AsServer,
      Place::Dm | Place::Group => Verdict::Skip,
   }
}

/// Whether a server message shows, going by your settings for its channel.
#[must_use]
pub fn server_wants(muted: bool, level: Level, content: &str, me: u64) -> bool {
   !muted
      && match level {
         Level::All => true,
         Level::Nothing => false,
         Level::Mentions => {
            content.contains(&format!("<@{me}>")) || content.contains(&format!("<@!{me}>"))
         },
      }
}

/// Ids in a comma or space separated list.
#[must_use]
pub fn ids(list: &str) -> HashSet<u64> {
   list.split([',', ' ', ';', '\n'])
      .filter_map(|item| item.trim().parse().ok())
      .collect()
}

/// `content` with the people in `names` by name and custom emoji as `:name:`.
#[must_use]
pub fn plain(content: &str, names: &[(u64, String)]) -> String {
   let mut out = String::with_capacity(content.len());
   let mut rest = content;
   while let Some(at) = rest.find('<') {
      out.push_str(&rest[..at]);
      rest = &rest[at..];
      let written = rest.find('>').and_then(|end| Some((end, readable(&rest[1..end], names)?)));
      if let Some((end, text)) = written {
         out.push_str(&text);
         rest = &rest[end + 1..];
      } else {
         out.push('<');
         rest = &rest[1..];
      }
   }
   out.push_str(rest);
   out
}

/// The inside of one `<...>` as the chat shows it.
fn readable(inside: &str, names: &[(u64, String)]) -> Option<String> {
   if let Some(user) = inside.strip_prefix('@') {
      let user = user.strip_prefix('!').unwrap_or(user).parse::<u64>().ok()?;
      return names.iter().find(|(id, _)| *id == user).map(|(_, name)| format!("@{name}"));
   }
   let emoji = inside.strip_prefix("a:").or_else(|| inside.strip_prefix(':'))?;
   let (name, id) = emoji.split_once(':')?;
   id.parse::<u64>().ok()?;
   Some(format!(":{name}:"))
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
   cut(text, limit)
}

/// `text` cut to `limit` characters, with "..." when something is gone.
#[must_use]
pub fn cut(text: &str, limit: usize) -> String {
   let mut chars = text.chars();
   let kept: String = chars.by_ref().take(limit.max(1)).collect();
   if chars.next().is_some() {
      format!("{}...", kept.trim_end())
   } else {
      kept
   }
}

/// Where someone's picture is, or Discord's own for a person without one.
#[must_use]
pub fn avatar(user: u64, hash: Option<&str>) -> String {
   match hash.filter(|hash| !hash.is_empty()) {
      Some(hash) => format!("https://cdn.discordapp.com/avatars/{user}/{hash}.png?size=64"),
      None => format!("https://cdn.discordapp.com/embed/avatars/{}.png", (user >> 22) % 6),
   }
}

/// Field `number` of a protobuf message, when it holds bytes.
fn field(mut bytes: &[u8], number: u64) -> Option<&[u8]> {
   while !bytes.is_empty() {
      let key = varint(&mut bytes)?;
      let skip = match key & 7 {
         0 => {
            varint(&mut bytes)?;
            continue;
         },
         1 => 8,
         2 => usize::try_from(varint(&mut bytes)?).ok()?,
         5 => 4,
         _ => return None,
      };
      let value = bytes.get(..skip)?;
      if key == number << 3 | 2 {
         return Some(value);
      }
      bytes = &bytes[skip..];
   }
   None
}

fn varint(bytes: &mut &[u8]) -> Option<u64> {
   let mut value = 0_u64;
   for shift in (0..64).step_by(7) {
      let (&byte, rest) = bytes.split_first()?;
      *bytes = rest;
      value |= u64::from(byte & 0x7F) << shift;
      if byte & 0x80 == 0 {
         return Some(value);
      }
   }
   None
}

/// Whether Discord's saved account settings have you on Do Not Disturb: the
/// wrapped text in field 1 of the status settings, field 11.
#[must_use]
pub fn saved_dnd(settings: &[u8]) -> bool {
   field(settings, 11)
      .and_then(|status| field(status, 1))
      .and_then(|status| field(status, 1))
      == Some(b"dnd")
}

#[cfg(test)]
mod tests {
   use super::*;

   fn rules() -> Rules {
      Rules {
         dms:            true,
         groups:         false,
         ignore_bots:    false,
         ignored_users:  ids("5, 6"),
         always_channel: ids("77"),
      }
   }

   fn seen(author: u64, place: Place) -> Seen {
      Seen {
         me: 1,
         author,
         channel: 10,
         place,
         bot: false,
         open: false,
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
   fn verdicts() {
      let rules = rules();
      assert_eq!(verdict(&seen(2, Place::Dm), &rules), Verdict::UnlessMuted);
      assert_eq!(verdict(&seen(1, Place::Dm), &rules), Verdict::Skip);
      assert_eq!(verdict(&seen(5, Place::Dm), &rules), Verdict::Skip);
      assert_eq!(verdict(&seen(2, Place::Group), &rules), Verdict::Skip);
      assert_eq!(verdict(&seen(2, Place::Server), &rules), Verdict::AsServer);
      let always = Seen { channel: 77, ..seen(2, Place::Server) };
      assert_eq!(verdict(&always, &rules), Verdict::Show);
      let open = Seen { open: true, ..always };
      assert_eq!(verdict(&open, &rules), Verdict::Skip);
      let bot = Seen { bot: true, ..seen(2, Place::Dm) };
      assert_eq!(verdict(&bot, &rules), Verdict::UnlessMuted);
      let no_bots = Rules { ignore_bots: true, ..rules };
      assert_eq!(verdict(&bot, &no_bots), Verdict::Skip);
   }

   #[test]
   fn levels() {
      assert_eq!(Level::of(None, None), Level::Nothing);
      assert_eq!(Level::of(None, Some(0)), Level::All);
      assert_eq!(Level::of(None, Some(3)), Level::Mentions);
      assert_eq!(Level::of(Some(2), Some(0)), Level::Nothing);
      assert_eq!(Level::of(Some(3), Some(0)), Level::All);
      assert_eq!(Level::of(Some(0), Some(2)), Level::All);
   }

   #[test]
   fn servers() {
      assert!(server_wants(false, Level::All, "hi", 1));
      assert!(!server_wants(true, Level::All, "hi", 1));
      assert!(!server_wants(false, Level::Mentions, "hi <@12>", 1));
      assert!(server_wants(false, Level::Mentions, "hi <@1>", 1));
      assert!(!server_wants(false, Level::Nothing, "hi <@1>", 1));
   }

   #[test]
   fn previews() {
      assert_eq!(preview("hello", 0, 10), "hello");
      assert_eq!(preview("hello world", 0, 5), "hello...");
      assert_eq!(preview("  ", 2, 5), "Sent 2 files");
      assert_eq!(preview("", 0, 5), "Sent a message");
   }

   #[test]
   fn marks_read_as_names() {
      let names = [(5, "amy".to_owned())];
      assert_eq!(plain("hi <@5> <@!5> <@6>", &names), "hi @amy @amy <@6>");
      assert_eq!(plain("<a:wave:12><:ok:3> a < b > c", &names), ":wave::ok: a < b > c");
      assert_eq!(plain("5 < 6", &names), "5 < 6");
   }

   #[test]
   fn avatars() {
      assert!(avatar(9, Some("abc")).ends_with("/avatars/9/abc.png?size=64"));
      assert!(avatar(6 << 22, None).ends_with("/embed/avatars/0.png"));
   }

   #[test]
   fn status_from_saved_settings() {
      // Field 1 as a number, field 2 as bytes, then field 11 { 1 { 1 "dnd" } }.
      let saved = [8, 0x96, 1, 18, 2, 9, 9, 90, 7, 10, 5, 10, 3, b'd', b'n', b'd'];
      assert!(saved_dnd(&saved));
      let online = [90, 10, 10, 8, 10, 6, b'o', b'n', b'l', b'i', b'n', b'e'];
      assert!(!saved_dnd(&online));
      assert!(!saved_dnd(&saved[..12]));
      assert!(!saved_dnd(&[]));
   }
}
