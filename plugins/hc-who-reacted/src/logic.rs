//! Plain logic for Who Reacted: emoji paths, names and lists, with no Sunbird calls.

/// The reaction path segment for an emoji: `name:id` for a custom one, the character itself
/// otherwise, each byte outside the unreserved set percent-encoded as Discord expects.
#[must_use]
pub fn emoji_path(name: &str, id: Option<&str>) -> String {
   let mut path = encode(name);
   if let Some(id) = id {
      path.push(':');
      path.push_str(id);
   }
   path
}

fn encode(text: &str) -> String {
   let mut out = String::new();
   for byte in text.bytes() {
      match byte {
         b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(char::from(byte)),
         _ => out.push_str(&format!("%{byte:02X}")),
      }
   }
   out
}

/// The name shown for an emoji: `:name:` for a custom one, the character itself otherwise.
#[must_use]
pub fn emoji_label(name: &str, id: Option<&str>) -> String {
   if id.is_some() { format!(":{name}:") } else { name.to_owned() }
}

/// A person's name as one line: their display name, with the account name after it when the
/// two differ, and a bot mark for bots.
#[must_use]
pub fn person_name(username: &str, display: Option<&str>, bot: bool) -> String {
   let mut name = match display {
      Some(display) if !display.is_empty() && display != username => format!("{display} ({username})"),
      _ => username.to_owned(),
   };
   if bot {
      name.push_str(" [bot]");
   }
   name
}

/// The names as one block for copying, one per line.
#[must_use]
pub fn copy_list(names: &[String]) -> String {
   names.join("\n")
}

/// `count` as a short number, with a plus when the list was cut.
#[must_use]
pub fn count_label(count: u64, cut: bool) -> String {
   if cut { format!("{count}+") } else { count.to_string() }
}

/// The heading over one emoji's list: the emoji and how many reacted, saying when only part of
/// them is shown.
#[must_use]
pub fn heading(emoji: &str, total: u64, shown: usize) -> String {
   let shown = shown as u64;
   if shown < total {
      format!("{emoji}  {total} (showing {shown})")
   } else {
      format!("{emoji}  {total}")
   }
}

/// How many people to ask Discord for, kept inside the 1 to 100 it allows.
#[must_use]
pub fn page_limit(wanted: f64) -> u32 {
   if wanted.is_nan() {
      return 25;
   }
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped first")]
   let limit = wanted.clamp(1.0, 100.0) as u32;
   limit
}

/// Milliseconds to wait from a "slow down" answer's `retry_after` seconds, one second when it
/// has none, and never more than a minute.
#[must_use]
pub fn retry_after_ms(body: &str) -> u32 {
   let Some(start) = body.find("\"retry_after\"") else {
      return 1000;
   };
   let tail = body[start + 13..].trim_start_matches([' ', ':']);
   let number: String = tail.chars().take_while(|letter| letter.is_ascii_digit() || *letter == '.').collect();
   number.parse::<f64>().ok().filter(|secs| secs.is_finite() && *secs >= 0.0).map_or(1000, |secs| {
      #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped first")]
      let ms = (secs * 1000.0).clamp(0.0, 60_000.0) as u32;
      ms
   })
}

/// Discord's avatar address, or the default one for people without a picture.
#[must_use]
pub fn avatar_url(id: u64, hash: Option<&str>, size: u32) -> String {
   let size = size.clamp(16, 4096).next_power_of_two();
   match hash {
      Some(hash) if !hash.is_empty() => {
         let ext = if hash.starts_with("a_") { "gif" } else { "png" };
         format!("https://cdn.discordapp.com/avatars/{id}/{hash}.{ext}?size={size}")
      },
      _ => format!("https://cdn.discordapp.com/embed/avatars/{}.png", (id >> 22) % 6),
   }
}

#[cfg(test)]
mod tests {
   use super::{
      avatar_url,
      copy_list,
      count_label,
      emoji_label,
      emoji_path,
      heading,
      page_limit,
      person_name,
      retry_after_ms,
   };

   #[test]
   fn ascii_names_stay_readable() {
      assert_eq!(emoji_path("catJam", Some("123")), "catJam:123");
   }

   #[test]
   fn unicode_emoji_is_encoded() {
      assert_eq!(emoji_path("👍", None), "%F0%9F%91%8D");
      assert_eq!(emoji_path("❤️", None), "%E2%9D%A4%EF%B8%8F");
   }

   #[test]
   fn spaces_and_colons_are_encoded() {
      assert_eq!(emoji_path("a b", None), "a%20b");
      assert_eq!(emoji_path("a:b", None), "a%3Ab");
   }

   #[test]
   fn labels_name_custom_emoji() {
      assert_eq!(emoji_label("catJam", Some("1")), ":catJam:");
      assert_eq!(emoji_label("👍", None), "👍");
   }

   #[test]
   fn names_prefer_the_display_name() {
      assert_eq!(person_name("david", Some("David"), false), "David (david)");
      assert_eq!(person_name("david", Some("david"), false), "david");
      assert_eq!(person_name("david", Some(""), false), "david");
      assert_eq!(person_name("david", None, false), "david");
      assert_eq!(person_name("helper", Some("Helper"), true), "Helper (helper) [bot]");
   }

   #[test]
   fn copies_one_name_a_line() {
      let names = vec!["a".to_owned(), "b".to_owned()];
      assert_eq!(copy_list(&names), "a\nb");
      assert_eq!(copy_list(&[]), "");
   }

   #[test]
   fn counts_show_a_cut() {
      assert_eq!(count_label(3, false), "3");
      assert_eq!(count_label(3, true), "3+");
   }

   #[test]
   fn headings_say_when_cut() {
      assert_eq!(heading("👍", 3, 3), "👍  3");
      assert_eq!(heading("👍", 120, 25), "👍  120 (showing 25)");
      assert_eq!(heading("👍", 1, 4), "👍  1");
   }

   #[test]
   fn limits_stay_in_range() {
      assert_eq!(page_limit(0.0), 1);
      assert_eq!(page_limit(25.0), 25);
      assert_eq!(page_limit(500.0), 100);
      assert_eq!(page_limit(f64::NAN), 25);
   }

   #[test]
   fn retry_reads_seconds() {
      assert_eq!(retry_after_ms(r#"{"retry_after": 1.5}"#), 1500);
      assert_eq!(retry_after_ms("{}"), 1000);
      assert_eq!(retry_after_ms(r#"{"retry_after": 999}"#), 60_000);
   }

   #[test]
   fn avatars_fall_back_to_the_default() {
      assert_eq!(avatar_url(1, Some("abc"), 40), "https://cdn.discordapp.com/avatars/1/abc.png?size=64");
      assert_eq!(avatar_url(1, Some("a_x"), 64), "https://cdn.discordapp.com/avatars/1/a_x.gif?size=64");
      assert_eq!(avatar_url(6 << 22, None, 64), "https://cdn.discordapp.com/embed/avatars/0.png");
   }
}
