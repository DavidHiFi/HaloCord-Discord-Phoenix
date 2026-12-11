//! What a click on a message does, and the request paths those actions use.

/// Something a click on a message can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
   Nothing,
   Reply,
   Edit,
   Delete,
   React,
   Pin,
   CopyContent,
   CopyLink,
   CopyId,
   CopyUserId,
}

impl Act {
   /// Whether the action sends a request, so it runs after the click returns.
   #[must_use]
   pub const fn sends(self) -> bool {
      matches!(self, Self::Delete | Self::React | Self::Pin)
   }

   /// The action as it applies to someone else's message: their messages cannot be edited.
   #[must_use]
   pub const fn for_others(self) -> Self {
      match self {
         Self::Edit => Self::Nothing,
         other => other,
      }
   }
}

/// A message's link, as Discord's "Copy Message Link" gives it.
#[must_use]
pub fn link(guild: Option<u64>, channel: u64, id: u64) -> String {
   let guild = guild.map_or_else(|| "@me".to_owned(), |guild| guild.to_string());
   format!("https://discord.com/channels/{guild}/{channel}/{id}")
}

fn percent(text: &str) -> String {
   let mut out = String::with_capacity(text.len() * 3);
   for byte in text.bytes() {
      if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
         out.push(char::from(byte));
      } else {
         out.push_str(&format!("%{byte:02X}"));
      }
   }
   out
}

/// The emoji part of a reaction path for `text`: a plain emoji, `name:id`, or a custom emoji
/// as Discord writes it in a message (`<:name:id>` or `<a:name:id>`).
#[must_use]
pub fn reaction(text: &str) -> Option<String> {
   let text = text.trim();
   if text.is_empty() {
      return None;
   }
   let inner = text.strip_prefix('<').and_then(|rest| rest.strip_suffix('>'));
   if let Some(inner) = inner {
      let inner = inner.strip_prefix("a:").or_else(|| inner.strip_prefix(':'))?;
      let (name, id) = inner.split_once(':')?;
      return id.parse::<u64>().ok().map(|_| percent(&format!("{name}:{id}")));
   }
   Some(percent(text))
}

/// The request path for `act` on a message, and its method name.
#[must_use]
pub fn request(act: Act, channel: u64, id: u64, emoji: &str) -> Option<(&'static str, String)> {
   match act {
      Act::Delete => Some(("delete", format!("/channels/{channel}/messages/{id}"))),
      Act::Pin => Some(("put", format!("/channels/{channel}/pins/{id}"))),
      Act::React => {
         reaction(emoji).map(|emoji| ("put", format!("/channels/{channel}/messages/{id}/reactions/{emoji}/@me")))
      },
      _ => None,
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn links() {
      assert_eq!(link(Some(1), 2, 3), "https://discord.com/channels/1/2/3");
      assert_eq!(link(None, 2, 3), "https://discord.com/channels/@me/2/3");
   }

   #[test]
   fn reactions() {
      assert_eq!(reaction("💀").as_deref(), Some("%F0%9F%92%80"));
      assert_eq!(reaction("<:blob:123>").as_deref(), Some("blob%3A123"));
      assert_eq!(reaction("<a:spin:45>").as_deref(), Some("spin%3A45"));
      assert_eq!(reaction("<:bad:x>"), None);
      assert_eq!(reaction("  "), None);
   }

   #[test]
   fn requests() {
      assert_eq!(request(Act::Delete, 2, 3, ""), Some(("delete", "/channels/2/messages/3".to_owned())));
      assert_eq!(request(Act::Pin, 2, 3, ""), Some(("put", "/channels/2/pins/3".to_owned())));
      assert_eq!(
         request(Act::React, 2, 3, "👍"),
         Some(("put", "/channels/2/messages/3/reactions/%F0%9F%91%8D/@me".to_owned()))
      );
      assert_eq!(request(Act::React, 2, 3, ""), None);
      assert_eq!(request(Act::CopyId, 2, 3, ""), None);
   }

   #[test]
   fn others_cannot_be_edited() {
      assert_eq!(Act::Edit.for_others(), Act::Nothing);
      assert_eq!(Act::Reply.for_others(), Act::Reply);
      assert!(Act::Delete.sends() && !Act::CopyLink.sends());
   }
}
