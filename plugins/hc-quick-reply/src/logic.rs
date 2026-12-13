//! Walking the messages in a channel, as Vencord's QuickReply does: from
//! the message being replied to, one step older or newer, wrapping to the
//! newest when there is no current one.

/// The next id from `current` in the oldest-to-newest `ids`, or the newest
/// when `current` is none or no longer listed. Stepping past either end
/// gives none, like the original.
#[must_use]
pub fn next_id(current: Option<u64>, ids: &[u64], up: bool) -> Option<u64> {
   let found = current.and_then(|id| ids.iter().position(|held| *held == id));
   match found {
      None => ids.last().copied(),
      Some(at) if up => at.checked_sub(1).and_then(|at| ids.get(at).copied()),
      Some(at) => ids.get(at + 1).copied(),
   }
}

/// Whether a message of this Discord type can be replied to: a normal
/// message or a reply.
#[must_use]
pub fn replyable(kind: u64) -> bool {
   matches!(kind, 0 | 19)
}

/// Whether a message carries the ephemeral flag (only you can see it).
#[must_use]
pub fn ephemeral(flags: u64) -> bool {
   flags & 64 != 0
}

/// Keys like `ctrl+up`, which need Ctrl or Alt so typing never sets them
/// off. The key is kept lower case, as GPUI names it.
#[derive(PartialEq, Eq, Debug)]
pub struct Keys {
   pub key:   String,
   pub ctrl:  bool,
   pub shift: bool,
   pub alt:   bool,
}

#[must_use]
pub fn shortcut(text: &str) -> Option<Keys> {
   let mut keys = Keys { key: String::new(), ctrl: false, shift: false, alt: false };
   for part in text.split('+').map(str::trim).filter(|part| !part.is_empty()) {
      match part.to_ascii_lowercase().as_str() {
         "ctrl" | "control" | "cmd" | "command" => keys.ctrl = true,
         "shift" => keys.shift = true,
         "alt" | "option" => keys.alt = true,
         _ if keys.key.is_empty() => keys.key = part.to_ascii_lowercase(),
         _ => return None,
      }
   }
   (!keys.key.is_empty() && (keys.ctrl || keys.alt)).then_some(keys)
}

/// The pending-reply command's argument JSON for plain ids:
/// the reply to set, or a reply of none to clear it.
#[must_use]
pub fn reply_args(channel: u64, reply: Option<(u64, u64)>, mention: bool, toggle: bool) -> String {
   match reply {
      Some((message, author)) => format!(
         "{{\"channel_id\":\"{channel}\",\"reply\":{{\"message_id\":\"{message}\",\"author_id\":\"{author}\",\"should_mention\":{mention},\"show_mention_toggle\":{toggle},\"swiped\":false}}}}"
      ),
      None => format!("{{\"channel_id\":\"{channel}\",\"reply\":null}}"),
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn walking() {
      let ids = [10, 20, 30];
      assert_eq!(next_id(None, &ids, true), Some(30));
      assert_eq!(next_id(None, &ids, false), Some(30));
      assert_eq!(next_id(Some(99), &ids, true), Some(30));
      assert_eq!(next_id(Some(30), &ids, true), Some(20));
      assert_eq!(next_id(Some(20), &ids, false), Some(30));
      assert_eq!(next_id(Some(10), &ids, true), None);
      assert_eq!(next_id(Some(30), &ids, false), None);
      assert_eq!(next_id(None, &[], true), None);
   }

   #[test]
   fn kinds() {
      assert!(replyable(0));
      assert!(replyable(19));
      assert!(!replyable(18));
      assert!(ephemeral(64));
      assert!(!ephemeral(0));
   }

   #[test]
   fn keys() {
      assert_eq!(shortcut("ctrl+up").map(|keys| keys.key), Some("up".to_owned()));
      assert_eq!(shortcut("ctrl+shift+Down").map(|keys| keys.key), Some("down".to_owned()));
      assert_eq!(shortcut("up"), None);
      assert_eq!(shortcut(""), None);
      assert_eq!(shortcut("ctrl+up+down"), None);
   }

   #[test]
   fn args() {
      assert_eq!(
         reply_args(5, Some((7, 9)), true, false),
         "{\"channel_id\":\"5\",\"reply\":{\"message_id\":\"7\",\"author_id\":\"9\",\"should_mention\":true,\"show_mention_toggle\":false,\"swiped\":false}}"
      );
      assert_eq!(reply_args(5, None, true, true), "{\"channel_id\":\"5\",\"reply\":null}");
   }
}
