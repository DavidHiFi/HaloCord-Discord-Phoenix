//! Paths and answers for jumping to a channel's ends.

/// Which end of a channel to show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
   First,
   Latest,
}

impl End {
   /// The submenu row at `index`, in the order the rows are listed.
   #[must_use]
   pub const fn from_row(index: u32) -> Option<Self> {
      match index {
         0 => Some(Self::First),
         1 => Some(Self::Latest),
         _ => None,
      }
   }
}

/// The API path whose answer holds the one message at `end` of `channel`.
#[must_use]
pub fn end_path(channel: u64, end: End) -> String {
   match end {
      End::First => format!("/channels/{channel}/messages?after=0&limit=1"),
      End::Latest => format!("/channels/{channel}/messages?limit=1"),
   }
}

/// The search path for `author`'s first or last message in `channel` of `guild`, oldest first for
/// [`End::First`] like the original's message menu.
#[must_use]
pub fn author_path(guild: u64, channel: u64, author: u64, end: End) -> String {
   let order = match end {
      End::First => "asc",
      End::Latest => "desc",
   };
   format!("/guilds/{guild}/messages/search?author_id={author}&channel_id={channel}&sort_by=timestamp&sort_order={order}")
}

/// The message at `end` among the ids Discord sent, in case it ever sends more than one.
#[must_use]
pub fn pick(ids: &[u64], end: End) -> Option<u64> {
   match end {
      End::First => ids.iter().copied().min(),
      End::Latest => ids.iter().copied().max(),
   }
}

/// The milliseconds Discord asked to wait in a 429 answer, or a second when it said nothing.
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

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn author_search() {
      assert_eq!(
         author_path(1, 2, 3, End::First),
         "/guilds/1/messages/search?author_id=3&channel_id=2&sort_by=timestamp&sort_order=asc"
      );
      assert!(author_path(1, 2, 3, End::Latest).ends_with("sort_order=desc"));
   }

   #[test]
   fn rows() {
      assert_eq!(End::from_row(0), Some(End::First));
      assert_eq!(End::from_row(1), Some(End::Latest));
      assert_eq!(End::from_row(2), None);
   }

   #[test]
   fn paths() {
      assert_eq!(end_path(42, End::First), "/channels/42/messages?after=0&limit=1");
      assert_eq!(end_path(42, End::Latest), "/channels/42/messages?limit=1");
   }

   #[test]
   fn picks() {
      assert_eq!(pick(&[5, 3, 9], End::First), Some(3));
      assert_eq!(pick(&[5, 3, 9], End::Latest), Some(9));
      assert_eq!(pick(&[], End::First), None);
   }

   #[test]
   fn retry() {
      assert_eq!(retry_after_ms(r#"{"retry_after": 1.5}"#), 1500);
      assert_eq!(retry_after_ms("{}"), 1000);
      assert_eq!(retry_after_ms(r#"{"retry_after":999}"#), 60_000);
   }
}
