//! Pure helpers for Hide Media: the saved list of hidden messages and which fields a hidden
//! message loses. Nothing here touches the host, so it tests on its own.

use std::collections::VecDeque;

/// The message fields that hold media, each with the setting key that turns it on.
pub const FIELDS: [(&str, &str); 4] =
   [("attachments", "hideFiles"), ("embeds", "hideEmbeds"), ("sticker_items", "hideStickers"), ("components", "hideComponents")];

/// The hidden message IDs, oldest first, read from their saved JSON list. Anything that is not an
/// ID is skipped.
#[must_use]
pub fn load(saved: &str) -> VecDeque<u64> {
   let mut ids = VecDeque::new();
   for piece in saved.trim().trim_start_matches('[').trim_end_matches(']').split(',') {
      let cleaned = piece.trim().trim_matches('"');
      if let Ok(id) = cleaned.parse::<u64>()
         && id > 0
         && !ids.contains(&id)
      {
         ids.push_back(id);
      }
   }
   ids
}

/// The hidden IDs as a JSON list of strings, the shape Discord writes IDs in.
#[must_use]
pub fn save(ids: &VecDeque<u64>) -> String {
   let parts: Vec<String> = ids.iter().map(|id| format!("\"{id}\"")).collect();
   format!("[{}]", parts.join(","))
}

/// Hides `id`, or shows it again when it was hidden. True when it is hidden afterwards. The list
/// drops its oldest IDs past `most`.
pub fn toggle(ids: &mut VecDeque<u64>, id: u64, most: usize) -> bool {
   if let Some(at) = ids.iter().position(|kept| *kept == id) {
      ids.remove(at);
      return false;
   }
   ids.push_back(id);
   while ids.len() > most.max(1) {
      ids.pop_front();
   }
   true
}

/// How many hidden messages are remembered for a setting, kept between 100 and 20000.
#[must_use]
pub fn most(setting: f64) -> usize {
   if setting.is_finite() { setting.clamp(100.0, 20_000.0) as usize } else { 5_000 }
}

/// Whether a message with these counts of attachments, embeds, stickers and components has
/// media worth a Hide row.
#[must_use]
pub fn has_media(attachments: usize, embeds: usize, stickers: usize, components: usize) -> bool {
   attachments + embeds + stickers + components > 0
}

/// The API path that reads message `id` back from `channel`.
#[must_use]
pub fn around(channel: u64, id: u64) -> String {
   format!("/channels/{channel}/messages?around={id}&limit=1")
}

/// The placeholder line, or nothing when the placeholder setting is off.
#[must_use]
pub fn placeholder(text: &str, show: bool) -> Option<String> {
   let trimmed = text.trim();
   if !show {
      return None;
   }
   Some(if trimmed.is_empty() { "Media hidden".to_owned() } else { trimmed.to_owned() })
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn loads_and_saves() {
      let ids = load(r#"["12","34", "12", "x", "0", 56]"#);
      assert_eq!(ids, VecDeque::from(vec![12, 34, 56]));
      assert_eq!(save(&ids), r#"["12","34","56"]"#);
      assert!(load("").is_empty());
      assert!(load("[]").is_empty());
      assert!(load("not json").is_empty());
   }

   #[test]
   fn toggles_and_caps() {
      let mut ids = VecDeque::new();
      assert!(toggle(&mut ids, 1, 3));
      assert!(toggle(&mut ids, 2, 3));
      assert!(!toggle(&mut ids, 1, 3));
      assert_eq!(ids, VecDeque::from(vec![2]));
      assert!(toggle(&mut ids, 3, 2));
      assert!(toggle(&mut ids, 4, 2));
      assert_eq!(ids, VecDeque::from(vec![3, 4]));
      assert!(toggle(&mut ids, 5, 0));
      assert_eq!(ids, VecDeque::from(vec![5]));
   }

   #[test]
   fn reads_most() {
      assert_eq!(most(5_000.0), 5_000);
      assert_eq!(most(1.0), 100);
      assert_eq!(most(1e9), 20_000);
      assert_eq!(most(f64::INFINITY), 5_000);
   }

   #[test]
   fn spots_media() {
      assert!(!has_media(0, 0, 0, 0));
      assert!(has_media(1, 0, 0, 0));
      assert!(has_media(0, 0, 0, 2));
   }

   #[test]
   fn paths_and_lines() {
      assert_eq!(around(1, 2), "/channels/1/messages?around=2&limit=1");
      assert_eq!(placeholder("", true).as_deref(), Some("Media hidden"));
      assert_eq!(placeholder("  Hidden  ", true).as_deref(), Some("Hidden"));
      assert_eq!(placeholder("x", false), None);
   }

   #[test]
   fn field_keys_are_unique() {
      for (at, (field, key)) in FIELDS.iter().enumerate() {
         assert!(FIELDS.iter().skip(at + 1).all(|(other, other_key)| other != field && other_key != key));
      }
   }
}
