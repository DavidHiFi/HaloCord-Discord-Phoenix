//! The activity JSON Custom RPC shows.

use std::fmt::Write as _;

/// What the activity shows. Empty text means leave that part out.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Look {
   /// 0 playing, 2 listening, 3 watching, 5 competing.
   pub kind:        u8,
   pub details:     String,
   pub state:       String,
   pub large_image: String,
   pub large_text:  String,
   pub small_image: String,
   pub small_text:  String,
   /// Up to two, each a label and a link.
   pub buttons:     Vec<(String, String)>,
   /// (in the party, the most in it) when both are set.
   pub party:       Option<(u32, u32)>,
   /// Start time in milliseconds since the Unix epoch, for the elapsed timer.
   pub start:       Option<u64>,
}

/// A client ID from the setting, if it is one.
#[must_use]
pub fn app_id(text: &str) -> Option<u64> {
   let text = text.trim();
   (text.len() >= 15 && text.len() <= 21).then(|| text.parse().ok()).flatten().filter(|id| *id > 0)
}

fn json_string(text: &str, out: &mut String) {
   out.push('"');
   for letter in text.chars() {
      match letter {
         '"' => out.push_str("\\\""),
         '\\' => out.push_str("\\\\"),
         '\n' => out.push_str("\\n"),
         '\r' => out.push_str("\\r"),
         '\t' => out.push_str("\\t"),
         letter if u32::from(letter) < 0x20 => {
            let _ = write!(out, "\\u{:04x}", u32::from(letter));
         },
         letter => out.push(letter),
      }
   }
   out.push('"');
}

/// Discord wants 2 to 128 letters in each line; shorter is padded, longer is cut.
fn line(text: &str) -> Option<String> {
   let text = text.trim();
   if text.is_empty() {
      return None;
   }
   let mut line: String = text.chars().take(128).collect();
   while line.chars().count() < 2 {
      line.push(' ');
   }
   Some(line)
}

fn is_link(text: &str) -> bool {
   let text = text.trim();
   text.starts_with("https://") || text.starts_with("http://")
}

/// The RPC activity object for `look`.
#[must_use]
pub fn activity(look: &Look) -> String {
   let kind = if matches!(look.kind, 0 | 2 | 3 | 5) { look.kind } else { 0 };
   let mut out = format!("{{\"type\":{kind}");
   for (key, value) in [("details", &look.details), ("state", &look.state)] {
      if let Some(value) = line(value) {
         let _ = write!(out, ",\"{key}\":");
         json_string(&value, &mut out);
      }
   }
   let assets: Vec<(&str, &String)> = [
      ("large_image", &look.large_image),
      ("large_text", &look.large_text),
      ("small_image", &look.small_image),
      ("small_text", &look.small_text),
   ]
   .into_iter()
   .filter(|(_, value)| !value.trim().is_empty())
   .collect();
   if !assets.is_empty() {
      out.push_str(",\"assets\":{");
      for (index, (key, value)) in assets.into_iter().enumerate() {
         if index > 0 {
            out.push(',');
         }
         let _ = write!(out, "\"{key}\":");
         json_string(value.trim(), &mut out);
      }
      out.push('}');
   }
   let buttons: Vec<&(String, String)> =
      look.buttons.iter().filter(|(label, url)| !label.trim().is_empty() && is_link(url)).take(2).collect();
   if !buttons.is_empty() {
      out.push_str(",\"buttons\":[");
      for (index, (label, url)) in buttons.into_iter().enumerate() {
         if index > 0 {
            out.push(',');
         }
         out.push_str("{\"label\":");
         let label: String = label.trim().chars().take(32).collect();
         json_string(&label, &mut out);
         out.push_str(",\"url\":");
         json_string(url.trim(), &mut out);
         out.push('}');
      }
      out.push(']');
   }
   if let Some(party) = look.party.filter(|party| party.0 > 0 && party.1 > 0) {
      let _ = write!(out, ",\"party\":{{\"size\":[{},{}]}}", party.0, party.1);
   }
   if let Some(start) = look.start {
      let _ = write!(out, ",\"timestamps\":{{\"start\":{start}}}");
   }
   out.push('}');
   out
}

/// Milliseconds to wait before try number `tries` (counted from 1) after a
/// failure: 2 s, doubling to a minute, so a closed socket costs one quiet try
/// a minute instead of one every 2 s.
#[must_use]
pub fn retry_wait(tries: u32) -> u32 {
   2_000u32.saturating_mul(1 << tries.saturating_sub(1).min(5)).min(60_000)
}

/// Failed tries before the one toast that says why.
pub const TOAST_AFTER: u32 = 5;

/// The toast for a failure `err` from the host, in words that name the cause.
#[must_use]
pub fn trouble(err: &str) -> &'static str {
   let lower = err.to_ascii_lowercase();
   if lower.contains("client id") || lower.contains("client_id") || lower.contains("application") {
      "Custom RPC: Discord does not know that app ID. Check the App ID setting"
   } else if lower.contains("refused") && !lower.contains("logout") {
      "Custom RPC: Discord turned the activity down. Check the text and image settings"
   } else {
      "Custom RPC: Discord's activity link is closed for now. It keeps trying every minute"
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn retries_back_off_to_a_minute() {
      let waits: Vec<u32> = (1..=8).map(retry_wait).collect();
      assert_eq!(waits, [2_000, 4_000, 8_000, 16_000, 32_000, 60_000, 60_000, 60_000]);
      assert_eq!(retry_wait(0), 2_000);
      assert_eq!(retry_wait(u32::MAX), 60_000);
   }

   #[test]
   fn the_toast_names_the_cause() {
      assert!(trouble("Discord refused: Invalid Client ID").contains("app ID"));
      assert!(trouble("Discord refused: User logout").contains("keeps trying"));
      assert!(trouble("the RPC socket: The pipe is being closed. (os error 232)").contains("keeps trying"));
      assert!(trouble("this client's RPC socket is not open").contains("keeps trying"));
      assert!(trouble("Discord refused: child \"activity\" fails").contains("text and image"));
   }

   #[test]
   fn reads_app_ids() {
      assert_eq!(app_id(" 1234567890123456789 "), Some(1_234_567_890_123_456_789));
      assert_eq!(app_id("123"), None);
      assert_eq!(app_id("abc"), None);
   }

   #[test]
   fn bare_activity() {
      assert_eq!(activity(&Look::default()), "{\"type\":0}");
      assert_eq!(activity(&Look { kind: 9, ..Look::default() }), "{\"type\":0}");
   }

   #[test]
   fn full_activity() {
      let look = Look {
         kind:        2,
         details:     "Song \"A\"".to_owned(),
         state:       "x".to_owned(),
         large_image: "https://example.com/a.png".to_owned(),
         small_text:  "tip".to_owned(),
         buttons:     vec![
            ("Site".to_owned(), "https://example.com".to_owned()),
            ("Bad".to_owned(), "example.com".to_owned()),
         ],
         start:       Some(5),
         ..Look::default()
      };
      assert_eq!(
         activity(&look),
         "{\"type\":2,\"details\":\"Song \\\"A\\\"\",\"state\":\"x \",\"assets\":{\"large_image\":\"https://example.com/a.png\",\"small_text\":\"tip\"},\"buttons\":[{\"label\":\"Site\",\"url\":\"https://example.com\"}],\"timestamps\":{\"start\":5}}"
      );
   }

   #[test]
   fn cuts_long_lines() {
      let look = Look { details: "a".repeat(300), ..Look::default() };
      assert_eq!(activity(&look).len(), "{\"type\":0,\"details\":\"\"}".len() + 128);
   }

   #[test]
   fn party_only_when_both_set() {
      let both = Look { party: Some((1, 30)), ..Look::default() };
      assert_eq!(activity(&both), "{\"type\":0,\"party\":{\"size\":[1,30]}}");
      let no_size = Look { party: Some((0, 30)), ..Look::default() };
      assert_eq!(activity(&no_size), "{\"type\":0}");
      let no_most = Look { party: Some((1, 0)), ..Look::default() };
      assert_eq!(activity(&no_most), "{\"type\":0}");
   }
}
