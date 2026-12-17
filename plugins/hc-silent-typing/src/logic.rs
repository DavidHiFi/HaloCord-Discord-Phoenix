//! The on/off maths of Silent Typing, exactly as the original plugin read
//! them: a global switch, and in per-chat mode a list of chats (guild ids in
//! servers, channel ids in DMs) where typing shows as usual.

/// Splits the disabled-for setting into trimmed, nonempty ids.
#[must_use]
pub fn list(setting: &str) -> Vec<u64> {
   setting
      .split(',')
      .filter_map(|piece| piece.trim().parse::<u64>().ok())
      .collect()
}

/// The setting text for a disabled list.
#[must_use]
pub fn render(ids: &[u64]) -> String {
   ids.iter().map(u64::to_string).collect::<Vec<_>>().join(", ")
}

/// Whether typing is silent in the chat whose guild-or-channel id is `id`:
/// the global switch on, and, in per-chat mode, `id` not on the list.
#[must_use]
pub fn silent(global: bool, specific: bool, disabled: &[u64], id: u64) -> bool {
   global && (!specific || !disabled.contains(&id))
}

/// What the button does on a press: turn the global switch, or, in per-chat
/// mode with the switch already on, put this chat on or off the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
   /// Flip the global switch.
   Global,
   /// Flip `id` in the disabled list.
   Chat(u64),
}

/// The press outcome for a chat identified by `id`.
#[must_use]
pub fn press(global: bool, specific: bool, id: u64) -> Press {
   if specific && global {
      Press::Chat(id)
   } else {
      Press::Global
   }
}

/// The header button's words, which speak for the global switch.
#[must_use]
pub const fn header_label(enabled: bool) -> &'static str {
   if enabled { "Silent Typing: ON" } else { "Silent Typing: OFF" }
}

/// The chat bar button's words: what a press would do here.
#[must_use]
pub const fn chat_label(global: bool, specific: bool, silent: bool, server: bool) -> &'static str {
   match (specific, global, silent, server) {
      (true, false, ..) => "Re-enable Silent Typing globally",
      (true, true, true, true) => "Disable Silent Typing for current guild",
      (true, true, true, false) => "Disable Silent Typing for current user",
      (true, true, false, true) => "Enable Silent Typing for current guild",
      (true, true, false, false) => "Enable Silent Typing for current user",
      (false, _, true, _) => "Disable Silent Typing",
      (false, _, false, _) => "Enable Silent Typing",
   }
}

/// The words after `/silenttype` as a switch value, or none to just flip
/// whichever way it is now.
#[must_use]
pub fn wanted(words: &str) -> Option<bool> {
   match words.trim().to_ascii_lowercase().as_str() {
      "true" | "on" | "1" | "yes" => Some(true),
      "false" | "off" | "0" | "no" => Some(false),
      _ => None,
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn global_switch_rules_everywhere() {
      assert!(silent(true, false, &[], 9));
      assert!(!silent(false, false, &[], 9));
      assert!(!silent(false, true, &[], 9));
   }

   #[test]
   fn per_chat_list_excepts() {
      assert!(silent(true, true, &[1, 2], 3));
      assert!(!silent(true, true, &[1, 2], 2));
      assert_eq!(list("1, 2,,x,3"), vec![1, 2, 3]);
      assert_eq!(render(&[1, 2]), "1, 2");
   }

   #[test]
   fn press_flips_global_unless_per_chat_and_on() {
      assert_eq!(press(false, true, 7), Press::Global);
      assert_eq!(press(true, false, 7), Press::Global);
      assert_eq!(press(true, true, 7), Press::Chat(7));
   }

   #[test]
   fn command_words_parse() {
      assert_eq!(wanted("true"), Some(true));
      assert_eq!(wanted(" Off "), Some(false));
      assert_eq!(wanted(""), None);
      assert_eq!(wanted("maybe"), None);
   }

   #[test]
   fn buttons_say_what_the_original_said() {
      assert_eq!(header_label(true), "Silent Typing: ON");
      assert_eq!(chat_label(true, false, true, true), "Disable Silent Typing");
      assert_eq!(chat_label(false, true, false, true), "Re-enable Silent Typing globally");
      assert_eq!(chat_label(true, true, false, false), "Enable Silent Typing for current user");
   }
}
