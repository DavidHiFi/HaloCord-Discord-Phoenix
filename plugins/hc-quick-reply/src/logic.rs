//! Walking the messages in a channel, as Vencord's QuickReply does: from
//! the message being replied to, one step older or newer, wrapping to the
//! newest when there is no current one.

/// Result of looking up a step in the oldest-to-newest message list.
#[derive(Debug, PartialEq, Eq)]
pub enum ReplyStep {
   Keep,
   Clear,
   Select { message: u64, author: u64 },
}

#[must_use]
pub fn next_reply(current: Option<u64>, messages: Option<&[(u64, u64)]>, up: bool) -> ReplyStep {
   let Some(messages) = messages.filter(|messages| !messages.is_empty()) else {
      return ReplyStep::Keep;
   };
   let found = current.and_then(|id| messages.iter().position(|(message, _)| *message == id));
   let target = match found {
      None => messages.last(),
      Some(at) if up => at.checked_sub(1).and_then(|at| messages.get(at)),
      Some(at) => messages.get(at + 1),
   };
   match target {
      Some(&(message, author)) => ReplyStep::Select { message, author },
      None => ReplyStep::Clear,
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
      let messages = Some([(10, 1), (20, 2), (30, 3)].as_slice());
      let newest = ReplyStep::Select { message: 30, author: 3 };
      assert_eq!(next_reply(None, messages, true), newest);
      assert_eq!(next_reply(None, messages, false), newest);
      assert_eq!(next_reply(Some(99), messages, true), newest);
      assert_eq!(next_reply(Some(30), messages, true), ReplyStep::Select { message: 20, author: 2 });
      assert_eq!(next_reply(Some(20), messages, false), newest);
      assert_eq!(next_reply(Some(10), messages, true), ReplyStep::Clear);
      assert_eq!(next_reply(Some(30), messages, false), ReplyStep::Clear);
   }

   #[test]
   fn keeps_pending_reply_when_history_fails_or_has_no_eligible_messages() {
      assert_eq!(next_reply(Some(30), None, true), ReplyStep::Keep);
      assert_eq!(next_reply(Some(30), Some(&[]), true), ReplyStep::Keep);
      assert_eq!(next_reply(None, Some(&[]), false), ReplyStep::Keep);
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
