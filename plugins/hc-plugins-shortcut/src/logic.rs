/// The longest plugin name the host accepts, in bytes.
pub const NAME_LIMIT: usize = 64;

/// The least a retry waits, in ms.
const RETRY_MS: u32 = 250;
/// The most a retry waits, in ms, so a client that never shows the user area is
/// asked a few times a minute instead of every frame.
const RETRY_MAX_MS: u32 = 30_000;

/// The most tries at adding the user panel before it waits for a setting
/// change: at the capped wait that is well over half an hour.
pub const RETRIES: u32 = 120;

/// How long to wait before the next try at adding the user panel, in ms: short
/// at first, then slower, never past the cap.
#[must_use]
pub fn retry_wait(tries: u32) -> u32 {
   RETRY_MS.saturating_mul(tries.max(1)).min(RETRY_MAX_MS)
}

/// Whether another try at adding the panel is worth it.
#[must_use]
pub fn retry(tries: u32) -> bool {
   tries < RETRIES
}

/// The plugin the button should open: `None` for the list of every plugin, or the trimmed name
/// when it is short enough and has no control characters.
#[must_use]
pub fn target(name: &str) -> Option<&str> {
   let name = name.trim();
   (!name.is_empty() && name.len() <= NAME_LIMIT && !name.chars().any(char::is_control))
      .then_some(name)
}

/// The panel's title: the user's text, or `fallback` when that is blank.
#[must_use]
pub fn title<'a>(text: &'a str, fallback: &'a str) -> &'a str {
   let text = text.trim();
   if text.is_empty() { fallback } else { text }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn blank_names_open_the_list() {
      assert_eq!(target(""), None);
      assert_eq!(target("   "), None);
   }

   #[test]
   fn names_are_trimmed() {
      assert_eq!(target("  hc-top-bar "), Some("hc-top-bar"));
   }

   #[test]
   fn long_or_broken_names_open_the_list() {
      assert_eq!(target(&"a".repeat(NAME_LIMIT + 1)), None);
      assert_eq!(target(&"a".repeat(NAME_LIMIT)).map(str::len), Some(NAME_LIMIT));
      assert_eq!(target("hc-top\nbar"), None);
   }

   #[test]
   fn blank_titles_fall_back() {
      assert_eq!(title("  ", "Plugins"), "Plugins");
      assert_eq!(title(" Mods ", "Plugins"), "Mods");
   }

   #[test]
   fn retries_are_bounded() {
      assert!(retry(0));
      assert!(retry(RETRIES - 1));
      assert!(!retry(RETRIES));
      assert!(!retry(u32::MAX));
   }

   #[test]
   fn retries_back_off_to_a_cap() {
      assert_eq!(retry_wait(0), RETRY_MS);
      assert_eq!(retry_wait(1), RETRY_MS);
      assert_eq!(retry_wait(2), 2 * RETRY_MS);
      assert_eq!(retry_wait(1000), RETRY_MAX_MS);
      assert!(retry_wait(u32::MAX) <= RETRY_MAX_MS);
   }
}
