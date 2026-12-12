//! Pure helpers for Sticker Paste: the staged list for a channel and the message body that sends
//! it. Nothing here touches the host, so it tests on its own.

/// Discord sends at most this many stickers in one message.
pub const MOST: usize = 3;

/// What a pick did to a channel's staged stickers.
#[derive(Debug, PartialEq, Eq)]
pub enum Pick {
   Added,
   Removed,
   Full,
}

/// Adds `sticker` to `staged`, or takes it off when it is already there. A full list stays as it
/// is, or drops its oldest when `replace_oldest` is set.
pub fn pick(staged: &mut Vec<u64>, sticker: u64, most: usize, replace_oldest: bool) -> Pick {
   if let Some(at) = staged.iter().position(|kept| *kept == sticker) {
      staged.remove(at);
      return Pick::Removed;
   }
   let most = most.clamp(1, MOST);
   if staged.len() >= most {
      if !replace_oldest {
         return Pick::Full;
      }
      staged.drain(..=staged.len() - most);
   }
   staged.push(sticker);
   Pick::Added
}

/// The most stickers a message may carry for a setting, kept between 1 and 3.
#[must_use]
pub fn most(setting: f64) -> usize {
   if setting.is_finite() { setting.clamp(1.0, MOST as f64) as usize } else { 1 }
}

/// Whether stickers staged at `staged_at` have waited past the limit. A limit of 0 never ends.
#[must_use]
pub fn expired(staged_at: u64, now: u64, minutes: f64) -> bool {
   if !minutes.is_finite() || minutes <= 0.0 {
      return false;
   }
   let limit = (minutes.min(10_080.0) * 60_000.0) as u64;
   now.saturating_sub(staged_at) >= limit
}

/// `text` as a JSON string, quotes included.
#[must_use]
pub fn json_string(text: &str) -> String {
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

/// The body for `POST /channels/{id}/messages` carrying `text` and `stickers`. Text is left out
/// when blank, since a sticker alone is a whole message.
#[must_use]
pub fn body(text: &str, stickers: &[u64], nonce: u64) -> String {
   let ids: Vec<String> = stickers.iter().map(|id| format!("\"{id}\"")).collect();
   let mut fields = Vec::new();
   if !text.trim().is_empty() {
      fields.push(format!("\"content\":{}", json_string(text)));
   }
   fields.push(format!("\"sticker_ids\":[{}]", ids.join(",")));
   fields.push(format!("\"nonce\":\"{nonce}\""));
   format!("{{{}}}", fields.join(","))
}

/// The button label for `count` stickers staged in the channel on screen.
#[must_use]
pub fn label(count: usize, sends: bool) -> String {
   match (count, sends) {
      (0, _) => "No stickers staged".to_owned(),
      (1, true) => "Send the staged sticker".to_owned(),
      (n, true) => format!("Send the {n} staged stickers"),
      (1, false) => "Clear the staged sticker".to_owned(),
      (n, false) => format!("Clear the {n} staged stickers"),
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn picks_toggle() {
      let mut staged = Vec::new();
      assert_eq!(pick(&mut staged, 5, 3, false), Pick::Added);
      assert_eq!(pick(&mut staged, 6, 3, false), Pick::Added);
      assert_eq!(staged, vec![5, 6]);
      assert_eq!(pick(&mut staged, 5, 3, false), Pick::Removed);
      assert_eq!(staged, vec![6]);
   }

   #[test]
   fn full_lists_hold_or_roll() {
      let mut staged = vec![1, 2, 3];
      assert_eq!(pick(&mut staged, 4, 3, false), Pick::Full);
      assert_eq!(staged, vec![1, 2, 3]);
      assert_eq!(pick(&mut staged, 4, 3, true), Pick::Added);
      assert_eq!(staged, vec![2, 3, 4]);
      let mut one = vec![9];
      assert_eq!(pick(&mut one, 8, 1, true), Pick::Added);
      assert_eq!(one, vec![8]);
      let mut over = vec![1, 2, 3];
      assert_eq!(pick(&mut over, 7, 1, true), Pick::Added);
      assert_eq!(over, vec![7]);
   }

   #[test]
   fn reads_most() {
      assert_eq!(most(3.0), 3);
      assert_eq!(most(10.0), 3);
      assert_eq!(most(0.0), 1);
      assert_eq!(most(f64::NAN), 1);
   }

   #[test]
   fn time_limit() {
      assert!(!expired(0, 10_000_000, 0.0));
      assert!(!expired(1_000, 60_999, 1.0));
      assert!(expired(1_000, 61_000, 1.0));
      assert!(!expired(5_000, 1_000, 1.0));
      assert!(!expired(0, u64::MAX, f64::NAN));
   }

   #[test]
   fn builds_bodies() {
      assert_eq!(body("hi \"you\"\n", &[1, 22], 7), r#"{"content":"hi \"you\"\n","sticker_ids":["1","22"],"nonce":"7"}"#);
      assert_eq!(body("  ", &[3], 8), r#"{"sticker_ids":["3"],"nonce":"8"}"#);
      assert_eq!(json_string("a\u{1}\\"), "\"a\\u0001\\\\\"");
   }

   #[test]
   fn labels() {
      assert_eq!(label(0, true), "No stickers staged");
      assert_eq!(label(1, true), "Send the staged sticker");
      assert_eq!(label(2, true), "Send the 2 staged stickers");
      assert_eq!(label(3, false), "Clear the 3 staged stickers");
   }
}
