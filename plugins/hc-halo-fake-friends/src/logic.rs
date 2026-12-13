//! Fake friends and friend requests: the events that show them, and which requests about them
//! must never reach Discord.

/// Discord's relationship type for a friend.
pub const FRIEND: u8 = 1;
/// Discord's relationship type for a friend request someone sent you.
pub const INCOMING: u8 = 3;
/// The most fakes kept.
pub const MOST: usize = 200;

/// A request's method, as the guard needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
   Get,
   Post,
   Put,
   Patch,
   Delete,
}

/// What happens to a request about a fake.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guard {
   /// Not about a fake: it goes out.
   Keep,
   /// About a fake: it never leaves.
   Drop,
   /// Accepting a fake request: it never leaves, and the fake becomes a friend.
   Accept,
   /// Removing a fake (unfriend, ignore, cancel): it never leaves, and the fake goes away.
   Remove,
}

/// What a request about relationship `target` gets, when `kind` is the fake's type there.
#[must_use]
pub fn guard(verb: Verb, kind: Option<u8>) -> Guard {
   match (verb, kind) {
      (Verb::Get, _) | (_, None) => Guard::Keep,
      (Verb::Put, Some(INCOMING)) => Guard::Accept,
      (Verb::Delete, Some(_)) => Guard::Remove,
      (_, Some(_)) => Guard::Drop,
   }
}

/// The person a `/users/@me/relationships/{id}` path is about.
#[must_use]
pub fn target(path: &str) -> Option<u64> {
   let path = path.split(['?', '#']).next()?;
   let rest = path.strip_prefix("/users/@me/relationships/")?;
   let id = rest.split('/').next()?;
   if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
      return None;
   }
   id.parse().ok()
}

/// Whether `text` holds `id` as a whole number (quoted or not), so a body naming it is caught.
#[must_use]
pub fn names(text: &str, id: u64) -> bool {
   let needle = id.to_string();
   let bytes = text.as_bytes();
   let mut from = 0;
   while let Some(at) = text[from..].find(&needle) {
      let start = from + at;
      let end = start + needle.len();
      let before = start.checked_sub(1).map(|at| bytes[at]);
      let after = bytes.get(end).copied();
      if !before.is_some_and(|byte| byte.is_ascii_digit()) && !after.is_some_and(|byte| byte.is_ascii_digit()) {
         return true;
      }
      from = end;
   }
   false
}

/// `ms` since 1970 as the ISO 8601 time Discord writes, like `2026-12-12T10:00:00.000000+00:00`.
#[must_use]
pub fn iso(ms: u64) -> String {
   let seconds = ms / 1000;
   let days = i64::try_from(seconds / 86_400).unwrap_or(0);
   let of_day = seconds % 86_400;
   let (year, month, day) = civil(days);
   format!(
      "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}000+00:00",
      of_day / 3600,
      of_day % 3600 / 60,
      of_day % 60,
      ms % 1000
   )
}

/// The date `days` after 1970-01-01.
fn civil(days: i64) -> (i64, u32, u32) {
   let z = days + 719_468;
   let era = z.div_euclid(146_097);
   let of_era = z - era * 146_097;
   let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
   let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
   let month_index = (5 * of_year + 2) / 153;
   let day = u32::try_from(of_year - (153 * month_index + 2) / 5 + 1).unwrap_or(1);
   let month = u32::try_from(if month_index < 10 { month_index + 3 } else { month_index - 9 }).unwrap_or(1);
   let year = year_of_era + era * 400 + i64::from(month <= 2);
   (year, month, day)
}

/// The relationship object Discord sends for fake `id` of type `kind`, with `user` as JSON.
#[must_use]
pub fn relationship(id: u64, kind: u8, since: u64, user: &str) -> String {
   format!(
      "{{\"id\":\"{id}\",\"type\":{kind},\"nickname\":null,\"user\":{user},\"since\":\"{}\",\
       \"is_spam_request\":false,\"user_ignored\":false,\"should_notify\":false}}",
      iso(since)
   )
}

/// What a RELATIONSHIP_REMOVE carries for fake `id` of type `kind`.
#[must_use]
pub fn removal(id: u64, kind: u8) -> String {
   format!("{{\"id\":\"{id}\",\"type\":{kind},\"nickname\":null}}")
}

/// A user object for someone Discord would not describe.
#[must_use]
pub fn unknown_user(id: u64) -> String {
   format!(
      "{{\"id\":\"{id}\",\"username\":\"unknown\",\"global_name\":null,\"discriminator\":\"0\",\
       \"avatar\":null,\"public_flags\":0}}"
   )
}

/// Discord's relationship list `real` (each entry's id and JSON) with the fakes' entries after
/// it, skipping any person already in it.
#[must_use]
pub fn merge(real: &[(u64, String)], fakes: &[(u64, String)]) -> String {
   let mut all: Vec<&str> = real.iter().map(|(_, json)| json.as_str()).collect();
   for (id, json) in fakes {
      if !real.iter().any(|(known, _)| known == id) {
         all.push(json);
      }
   }
   format!("[{}]", all.join(","))
}

/// `text` with JSON's special characters escaped, in quotes.
#[must_use]
pub fn quoted(text: &str) -> String {
   let mut out = String::with_capacity(text.len() + 2);
   out.push('"');
   for c in text.chars() {
      match c {
         '"' => out.push_str("\\\""),
         '\\' => out.push_str("\\\\"),
         '\n' => out.push_str("\\n"),
         '\r' => out.push_str("\\r"),
         '\t' => out.push_str("\\t"),
         c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
         c => out.push(c),
      }
   }
   out.push('"');
   out
}

/// How a fake is described in a list: "Name (friend)" or "Name (request)".
#[must_use]
pub fn describe(name: &str, kind: u8) -> String {
   format!("{name} ({})", if kind == INCOMING { "request" } else { "friend" })
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn reads_only_one_persons_relationship_path() {
      assert_eq!(target("/users/@me/relationships/123"), Some(123));
      assert_eq!(target("/users/@me/relationships/123?x=1"), Some(123));
      assert_eq!(target("/users/@me/relationships/123/extra"), Some(123));
      assert_eq!(target("/users/@me/relationships"), None);
      assert_eq!(target("/users/@me/relationships/"), None);
      assert_eq!(target("/users/@me/relationships/bulk"), None);
      assert_eq!(target("/users/123/relationships"), None);
   }

   #[test]
   fn guard_keeps_reads_and_strangers() {
      assert_eq!(guard(Verb::Get, Some(FRIEND)), Guard::Keep);
      assert_eq!(guard(Verb::Put, None), Guard::Keep);
      assert_eq!(guard(Verb::Delete, None), Guard::Keep);
   }

   #[test]
   fn guard_never_lets_a_change_about_a_fake_out() {
      assert_eq!(guard(Verb::Put, Some(INCOMING)), Guard::Accept);
      assert_eq!(guard(Verb::Put, Some(FRIEND)), Guard::Drop);
      assert_eq!(guard(Verb::Post, Some(FRIEND)), Guard::Drop);
      assert_eq!(guard(Verb::Patch, Some(INCOMING)), Guard::Drop);
      assert_eq!(guard(Verb::Delete, Some(FRIEND)), Guard::Remove);
      assert_eq!(guard(Verb::Delete, Some(INCOMING)), Guard::Remove);
   }

   #[test]
   fn names_finds_whole_ids_only() {
      assert!(names("{\"user_ids\":[\"123\",\"456\"]}", 456));
      assert!(names("{\"id\":123}", 123));
      assert!(!names("{\"id\":\"1234\"}", 123));
      assert!(!names("{\"id\":\"9123\"}", 123));
      assert!(names("91234 123", 123));
      assert!(!names("", 123));
   }

   #[test]
   fn writes_discord_times() {
      assert_eq!(iso(0), "1970-01-01T00:00:00.000000+00:00");
      assert_eq!(iso(951_868_800_000), "2000-03-01T00:00:00.000000+00:00");
      assert_eq!(iso(1_797_069_600_123), "2026-12-12T10:00:00.123000+00:00");
      assert_eq!(iso(1_709_164_800_000), "2024-02-29T00:00:00.000000+00:00");
   }

   #[test]
   fn relationship_carries_the_type_and_user() {
      let json = relationship(5, INCOMING, 0, "{\"id\":\"5\"}");
      assert!(json.starts_with("{\"id\":\"5\",\"type\":3,\"nickname\":null,\"user\":{\"id\":\"5\"},"));
      assert!(json.contains("\"since\":\"1970-01-01T00:00:00.000000+00:00\""));
      assert_eq!(removal(5, FRIEND), "{\"id\":\"5\",\"type\":1,\"nickname\":null}");
   }

   #[test]
   fn merge_adds_fakes_after_the_real_list_once() {
      let real = vec![(1, "{\"id\":\"1\"}".to_owned())];
      let fakes = vec![(1, "{\"fake\":1}".to_owned()), (2, "{\"id\":\"2\"}".to_owned())];
      assert_eq!(merge(&real, &fakes), "[{\"id\":\"1\"},{\"id\":\"2\"}]");
      assert_eq!(merge(&[], &[]), "[]");
   }

   #[test]
   fn quoted_escapes_json() {
      assert_eq!(quoted("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
      assert_eq!(quoted("\u{1}"), "\"\\u0001\"");
   }

   #[test]
   fn describes_each_kind() {
      assert_eq!(describe("Sam", FRIEND), "Sam (friend)");
      assert_eq!(describe("Sam", INCOMING), "Sam (request)");
   }

   #[test]
   fn unknown_user_is_json_with_the_id() {
      assert!(unknown_user(9).starts_with("{\"id\":\"9\","));
   }
}
