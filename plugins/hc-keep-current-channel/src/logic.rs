//! The saved place, one per account.

/// The storage key for `user`'s place.
#[must_use]
pub fn key(user: u64) -> String {
   format!("place-{user}")
}

/// The stored form: a JSON string with the server (0 for DMs) and the channel, so snowflakes keep
/// every digit.
#[must_use]
pub fn encode(guild: Option<u64>, channel: u64) -> String {
   format!("\"{} {channel}\"", guild.unwrap_or(0))
}

/// The channel in what `encode` wrote. The server is looked up again when the channel opens: 0.1.0
/// wrote a server's channel as a DM whenever it could not tell.
#[must_use]
pub fn decode(json: &str) -> Option<u64> {
   let text = json.trim().strip_prefix('"')?.strip_suffix('"')?;
   let (guild, channel) = text.split_once(' ')?;
   guild.parse::<u64>().ok()?;
   channel.parse().ok().filter(|channel| *channel > 0)
}

/// Finds a channel's row in Discord's cache, unless it is in a server the cache does not hold. A
/// row's key is `<server>:<channel>`, both padded to 20 digits, with DMs under server zero.
pub const HOME: &str = "SELECT k FROM channels WHERE k LIKE ? AND (k LIKE \
                        '00000000000000000000:%' OR EXISTS (SELECT 1 FROM guilds WHERE guilds.k = \
                        substr(channels.k, 1, 20))) LIMIT 1";

/// What [`HOME`] looks for.
#[must_use]
pub fn key_pattern(channel: u64) -> String {
   format!("%:{channel:020}")
}

/// The server in a cache row's key, `None` inside for a DM. Nothing when the key is not
/// `channel`'s.
#[must_use]
pub fn home_of_key(key: &str, channel: u64) -> Option<Option<u64>> {
   let (guild, row) = key.split_once(':')?;
   if row.parse() != Ok(channel) {
      return None;
   }
   let guild: u64 = guild.parse().ok()?;
   Some((guild != 0).then_some(guild))
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn round_trips() {
      let channel = 1_234_567_890_123_456_789;
      assert_eq!(decode(&encode(Some(7), channel)), Some(channel));
      assert_eq!(decode(&encode(None, 42)), Some(42));
   }

   #[test]
   fn rejects_junk() {
      assert_eq!(decode("\"1 0\""), None);
      assert_eq!(decode("12"), None);
      assert_eq!(decode("\"a b\""), None);
   }

   #[test]
   fn a_row_key_names_the_server() {
      let key = format!("{:020}:{:020}", 7, 42);
      assert_eq!(home_of_key(&key, 42), Some(Some(7)));
      assert_eq!(home_of_key(&format!("{:020}:{:020}", 0, 42), 42), Some(None));
      assert!(key.ends_with(key_pattern(42).trim_start_matches('%')));
   }

   #[test]
   fn an_unknown_channel_has_no_home() {
      assert_eq!(home_of_key(&format!("{:020}:{:020}", 7, 42), 43), None);
      assert_eq!(home_of_key("", 42), None);
      assert_eq!(home_of_key("x:42", 42), None);
   }

   #[test]
   fn keys_per_account() {
      assert_eq!(key(7), "place-7");
   }
}
