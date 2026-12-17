//! The statuses and presets, when each one shows, and the bytes Discord stores a status in.

use hcs_logic::json;

pub const MIN_SECONDS: u32 = 5;
pub const MAX_SECONDS: u32 = 300;
pub const DEFAULT_SECONDS: u32 = 10;

/// The dot beside a name.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
   #[default]
   Online,
   Idle,
   Dnd,
   Invisible,
}

impl Kind {
   pub const ALL: [Self; 4] = [Self::Online, Self::Idle, Self::Dnd, Self::Invisible];

   #[must_use]
   pub const fn value(self) -> &'static str {
      match self {
         Self::Online => "online",
         Self::Idle => "idle",
         Self::Dnd => "dnd",
         Self::Invisible => "invisible",
      }
   }

   #[must_use]
   pub const fn label(self) -> &'static str {
      match self {
         Self::Online => "Online",
         Self::Idle => "Idle",
         Self::Dnd => "Do Not Disturb",
         Self::Invisible => "Invisible",
      }
   }

   #[must_use]
   pub const fn colour(self) -> u32 {
      match self {
         Self::Online => 0x23_A5_5A,
         Self::Idle => 0xF0_B2_32,
         Self::Dnd => 0xF2_3F_43,
         Self::Invisible => 0x80_84_8E,
      }
   }

   #[must_use]
   pub fn read(value: &str) -> Option<Self> {
      Self::ALL.into_iter().find(|kind| kind.value() == value)
   }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Emoji {
   /// The emoji itself when it is a standard one.
   pub name:     String,
   /// 0 for a standard emoji.
   pub id:       u64,
   pub animated: bool,
}

impl Emoji {
   #[must_use]
   pub fn url(&self) -> Option<String> {
      let kind = if self.animated { "gif" } else { "png" };
      (self.id != 0).then(|| format!("https://cdn.discordapp.com/emojis/{}.{kind}", self.id))
   }

   fn code(&self) -> String {
      match (self.id, self.animated) {
         (0, _) => self.name.clone(),
         (id, true) => format!("<a:{}:{id}>", self.name),
         (id, false) => format!("<:{}:{id}>", self.name),
      }
   }

   fn json(&self) -> Vec<(&'static str, String)> {
      let mut fields = vec![("emojiName", json::string(&self.name))];
      if self.id != 0 {
         fields.push(("emojiId", json::string(&self.id.to_string())));
         fields.push(("animated", self.animated.to_string()));
      }
      fields
   }
}

/// One status in the cycle.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Status {
   pub text:   String,
   pub emoji:  Option<Emoji>,
   pub preset: Option<String>,
   /// None leaves the dot as it is.
   pub kind:   Option<Kind>,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Preset {
   pub id:    String,
   pub name:  String,
   pub emoji: Option<Emoji>,
}

/// What the text field holds: the words, and the first `<:name:id>` in them as the emoji.
#[must_use]
pub fn parse_emoji(input: &str) -> (String, Option<Emoji>) {
   let input = input.strip_prefix('\\').unwrap_or(input);
   let found = input.match_indices('<').find_map(|(start, _)| {
      let rest = &input[start + 1..];
      let (animated, rest) = rest.strip_prefix('a').map_or((false, rest), |rest| (true, rest));
      let (name, rest) = rest.strip_prefix(':')?.split_once(':')?;
      let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
      let id = rest[..digits].parse().ok().filter(|id| *id != 0)?;
      let after = rest[digits..].strip_prefix('>')?;
      (!name.is_empty()).then(|| {
         let text = format!("{}{after}", &input[..start]).trim().to_owned();
         (text, Emoji { name: name.to_owned(), id, animated })
      })
   });
   found.map_or_else(|| (input.to_owned(), None), |(text, emoji)| (text, Some(emoji)))
}

/// `status` as it is typed, so an edit keeps its emoji.
#[must_use]
pub fn typed(status: &Status) -> String {
   status
      .emoji
      .as_ref()
      .map_or_else(|| status.text.clone(), |emoji| format!("{} {}", emoji.code(), status.text).trim().to_owned())
}

/// Reads the list version 0.1.0 kept: one status per line, with an optional emoji before a `|`.
#[must_use]
pub fn lines(text: &str) -> Vec<Status> {
   text
      .lines()
      .filter_map(|line| {
         let (emoji, text) = line.split_once('|').map_or(("", line.trim()), |(emoji, text)| (emoji.trim(), text.trim()));
         (!text.is_empty() || !emoji.is_empty()).then(|| Status {
            text: text.to_owned(),
            emoji: (!emoji.is_empty()).then(|| Emoji { name: emoji.to_owned(), id: 0, animated: false }),
            ..Status::default()
         })
      })
      .collect()
}

#[must_use]
pub fn statuses_json(list: &[Status]) -> String {
   json::array(list.iter().map(|status| {
      let mut fields = vec![("text", json::string(&status.text))];
      fields.extend(status.emoji.iter().flat_map(Emoji::json));
      fields.extend(status.preset.iter().map(|preset| ("preset", json::string(preset))));
      fields.extend(status.kind.map(|kind| ("status", json::string(kind.value()))));
      json::object(fields)
   }))
}

#[must_use]
pub fn presets_json(list: &[Preset]) -> String {
   json::array(list.iter().map(|preset| {
      let mut fields = vec![("id", json::string(&preset.id)), ("name", json::string(&preset.name))];
      fields.extend(preset.emoji.iter().flat_map(Emoji::json));
      json::object(fields)
   }))
}

/// The first number in `text` whose unit starts with `unit`, like the 2 in "2 min".
fn amount(text: &str, unit: char) -> Option<u32> {
   let mut rest = text;
   while let Some(start) = rest.find(|ch: char| ch.is_ascii_digit()) {
      rest = &rest[start..];
      let end = rest.find(|ch: char| !ch.is_ascii_digit()).unwrap_or(rest.len());
      let (digits, after) = rest.split_at(end);
      if after.trim_start().starts_with(unit) {
         return Some(digits.parse().unwrap_or(MAX_SECONDS));
      }
      rest = after;
   }
   None
}

/// Seconds out of "45", "45s" or "1m 30s", kept within what the plugin allows.
#[must_use]
pub fn parse_interval(input: &str) -> u32 {
   let text = input.trim().to_lowercase();
   let total = amount(&text, 'm').unwrap_or(0).saturating_mul(60).saturating_add(amount(&text, 's').unwrap_or(0));
   let total = if total == 0 { text.parse().unwrap_or(DEFAULT_SECONDS) } else { total };
   total.clamp(MIN_SECONDS, MAX_SECONDS)
}

#[must_use]
pub fn format_interval(seconds: u32) -> String {
   match (seconds / 60, seconds % 60) {
      (0, seconds) => format!("{seconds}s"),
      (minutes, 0) => format!("{minutes}m"),
      (minutes, seconds) => format!("{minutes}m {seconds}s"),
   }
}

/// Which status comes next. Shuffled, every status shows once before any shows again.
#[derive(Default)]
pub struct Order {
   at:   usize,
   size: usize,
   bag:  Vec<usize>,
   seed: u64,
}

impl Order {
   #[must_use]
   pub fn new(seed: u64) -> Self {
      Self { seed: seed | 1, ..Self::default() }
   }

   fn random(&mut self, below: usize) -> usize {
      self.seed ^= self.seed << 13;
      self.seed ^= self.seed >> 7;
      self.seed ^= self.seed << 17;
      usize::try_from(self.seed % below as u64).unwrap_or(0)
   }

   pub fn next(&mut self, count: usize, shuffle: bool) -> usize {
      if count <= 1 {
         self.at = 0;
         return 0;
      }
      if !shuffle {
         self.at = (self.at + 1) % count;
         return self.at;
      }
      if self.bag.is_empty() || self.size != count {
         self.size = count;
         self.bag = (0..count).collect();
         for at in (1..count).rev() {
            let other = self.random(at + 1);
            self.bag.swap(at, other);
         }
      }
      let mut next = self.bag.pop().unwrap_or(0);
      if next == self.at
         && let Some(other) = self.bag.pop()
      {
         self.bag.push(next);
         next = other;
      }
      self.at = next;
      next
   }
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[must_use]
pub fn base64(bytes: &[u8]) -> String {
   let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
   for chunk in bytes.chunks(3) {
      let word = chunk.iter().enumerate().fold(0u32, |word, (at, byte)| word | u32::from(*byte) << (16 - 8 * at));
      for at in 0..4 {
         if at <= chunk.len() {
            out.push(char::from(ALPHABET[(word >> (18 - 6 * at)) as usize & 63]));
         } else {
            out.push('=');
         }
      }
   }
   out
}

/// Bytes out of the hex text the client's store answers with.
#[must_use]
pub fn unhex(text: &str) -> Vec<u8> {
   let digit = |byte: u8| char::from(byte).to_digit(16).and_then(|digit| u8::try_from(digit).ok()).unwrap_or(0);
   text.as_bytes().chunks_exact(2).map(|pair| digit(pair[0]) << 4 | digit(pair[1])).collect()
}

fn varint(out: &mut Vec<u8>, mut value: u64) {
   while value >= 0x80 {
      out.push(u8::try_from(value & 0x7F).unwrap_or_default() | 0x80);
      value >>= 7;
   }
   out.push(u8::try_from(value).unwrap_or_default());
}

fn bytes_field(out: &mut Vec<u8>, field: u64, bytes: &[u8]) {
   varint(out, field << 3 | 2);
   varint(out, bytes.len() as u64);
   out.extend_from_slice(bytes);
}

fn fixed_field(out: &mut Vec<u8>, field: u64, value: u64) {
   varint(out, field << 3 | 1);
   out.extend_from_slice(&value.to_le_bytes());
}

fn read_varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
   let mut value = 0u64;
   for shift in (0..64).step_by(7) {
      let byte = *bytes.get(*at)?;
      *at += 1;
      value |= u64::from(byte & 0x7F) << shift;
      if byte < 0x80 {
         return Some(value);
      }
   }
   None
}

/// One field of a protobuf message.
struct Field<'a> {
   number: u64,
   /// The field with its key, as it was sent.
   whole:  &'a [u8],
   /// What a length-delimited field holds.
   inner:  &'a [u8],
}

fn fields(bytes: &[u8]) -> Option<Vec<Field<'_>>> {
   let mut out = Vec::new();
   let mut at = 0;
   while at < bytes.len() {
      let start = at;
      let key = read_varint(bytes, &mut at)?;
      let mut inner: &[u8] = &[];
      match key & 7 {
         0 => {
            read_varint(bytes, &mut at)?;
         },
         1 => at += 8,
         2 => {
            let size = usize::try_from(read_varint(bytes, &mut at)?).ok()?;
            let end = at.checked_add(size)?;
            inner = bytes.get(at..end)?;
            at = end;
         },
         5 => at += 4,
         _ => return None,
      }
      out.push(Field { number: key >> 3, whole: bytes.get(start..at)?, inner });
   }
   Some(out)
}

const STATUS: u64 = 11;
const DOT: u64 = 1;
const CUSTOM: u64 = 2;

/// Discord's settings with only the status part in them. The other status settings in `now`,
/// the settings the client holds, are sent along so they stay as they are. Never expires.
#[must_use]
pub fn encode(status: &Status, created_at: u64, now: &[u8]) -> Vec<u8> {
   let mut part = Vec::new();
   let held = fields(now).unwrap_or_default().into_iter().find(|field| field.number == STATUS);
   for field in held.and_then(|held| fields(held.inner)).unwrap_or_default() {
      if field.number != CUSTOM && !(field.number == DOT && status.kind.is_some()) {
         part.extend_from_slice(field.whole);
      }
   }
   if let Some(kind) = status.kind {
      let mut value = Vec::new();
      bytes_field(&mut value, 1, kind.value().as_bytes());
      bytes_field(&mut part, DOT, &value);
   }
   let mut custom = Vec::new();
   let text: String = status.text.chars().take(128).collect();
   let (name, id) = status.emoji.as_ref().map_or(("", 0), |emoji| (emoji.name.as_str(), emoji.id));
   bytes_field(&mut custom, 1, text.as_bytes());
   fixed_field(&mut custom, 2, id);
   bytes_field(&mut custom, 3, name.as_bytes());
   fixed_field(&mut custom, 4, 0);
   fixed_field(&mut custom, 5, created_at);
   bytes_field(&mut part, CUSTOM, &custom);
   let mut out = Vec::new();
   bytes_field(&mut out, STATUS, &part);
   out
}

/// Where to find someone's picture.
#[must_use]
pub fn avatar(user: u64, hash: &str) -> String {
   if hash.is_empty() {
      format!("https://cdn.discordapp.com/embed/avatars/{}.png", (user >> 22) % 6)
   } else {
      format!("https://cdn.discordapp.com/avatars/{user}/{hash}.png?size=64")
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   fn thonk() -> Emoji {
      Emoji { name: "thonk".to_owned(), id: 802_706_903_324_743_690, animated: false }
   }

   #[test]
   fn takes_the_emoji_out() {
      let (text, emoji) = parse_emoji("<:thonk:802706903324743690> My status text");
      assert_eq!(text, "My status text");
      assert_eq!(emoji, Some(thonk()));
      let (text, emoji) = parse_emoji("\\a < b <a:spin:5> c");
      assert_eq!(text, "a < b  c");
      assert!(emoji.is_some_and(|emoji| emoji.animated && emoji.id == 5));
      assert_eq!(parse_emoji("plain <:no:> text"), ("plain <:no:> text".to_owned(), None));
   }

   #[test]
   fn an_edit_keeps_the_emoji() {
      let status = Status { text: "hi".to_owned(), emoji: Some(thonk()), ..Status::default() };
      assert_eq!(parse_emoji(&typed(&status)), ("hi".to_owned(), Some(thonk())));
   }

   #[test]
   fn reads_the_old_lines() {
      let list = lines("Hello\n\n x | Busy \n|\n");
      assert_eq!(list.len(), 2);
      assert_eq!(list[0].text, "Hello");
      assert_eq!(list[1].emoji.as_ref().map(|emoji| emoji.name.as_str()), Some("x"));
   }

   #[test]
   fn writes_the_original_json() {
      let status = Status {
         text:   "hi".to_owned(),
         emoji:  Some(Emoji { name: "e".to_owned(), id: 7, animated: true }),
         preset: Some("Work".to_owned()),
         kind:   Some(Kind::Dnd),
      };
      assert_eq!(
         statuses_json(&[status]),
         r#"[{"text":"hi","emojiName":"e","emojiId":"7","animated":true,"preset":"Work","status":"dnd"}]"#
      );
      let preset = Preset { id: "1".to_owned(), name: "Work".to_owned(), emoji: None };
      assert_eq!(presets_json(&[preset]), r#"[{"id":"1","name":"Work"}]"#);
   }

   #[test]
   fn reads_intervals() {
      let cases = [("10s", 10), ("1m 30s", 90), ("2 min", 120), ("45", 45), ("1", 5), ("9m", 300), ("", 10), ("x", 10)];
      for (text, seconds) in cases {
         assert_eq!(parse_interval(text), seconds, "{text}");
      }
      assert_eq!(format_interval(45), "45s");
      assert_eq!(format_interval(120), "2m");
      assert_eq!(format_interval(90), "1m 30s");
   }

   #[test]
   fn steps_in_order_or_shuffled() {
      let mut order = Order::new(7);
      assert_eq!([order.next(3, false), order.next(3, false), order.next(3, false)], [1, 2, 0]);
      let mut last = 0;
      for _ in 0..40 {
         let next = order.next(4, true);
         assert_ne!(next, last);
         assert!(next < 4);
         last = next;
      }
      assert_eq!(order.next(1, true), 0);
   }

   #[test]
   fn keeps_the_other_status_settings() {
      assert_eq!(base64(b"Ma"), "TWE=");
      assert_eq!(unhex("0aFf"), [0x0A, 0xFF]);
      let mut held = Vec::new();
      bytes_field(&mut held, 1, b"\x0A\x04idle");
      bytes_field(&mut held, 2, b"old");
      bytes_field(&mut held, 3, b"\x08\x01");
      let mut now = Vec::new();
      bytes_field(&mut now, 4, b"other");
      bytes_field(&mut now, STATUS, &held);

      let part = |bytes: &[u8]| -> Vec<(u64, Vec<u8>)> {
         let top = fields(bytes).expect("a message");
         assert_eq!(top.len(), 1);
         assert_eq!(top[0].number, STATUS);
         let inner = fields(top[0].inner).expect("a status");
         inner.iter().map(|field| (field.number, field.inner.to_vec())).collect()
      };
      let mut status = Status { text: "new".to_owned(), ..Status::default() };
      let kept = part(&encode(&status, 1, &now));
      assert_eq!(kept.iter().map(|(number, _)| *number).collect::<Vec<_>>(), [1, 3, 2]);
      assert_eq!(kept[0].1, b"\x0A\x04idle");
      status.kind = Some(Kind::Dnd);
      let changed = part(&encode(&status, 1, &now));
      assert_eq!(changed[1], (1, b"\x0A\x03dnd".to_vec()));
      assert_eq!(part(&encode(&status, 1, b"\xFF")).len(), 2);
   }
}
