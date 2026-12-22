//! Remembering the voice channel to come back to.

/// The last voice channel seen, and when.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Last {
   /// 0 for a DM or group call.
   pub guild:   u64,
   pub channel: u64,
   /// Milliseconds since the Unix epoch.
   pub at:      u64,
}

/// Where an empty or ended call is left alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Prevent {
   None,
   Dms,
   Servers,
   Both,
}

/// When to rejoin.
#[derive(Clone, Copy)]
pub struct Rules {
   /// How long after leaving voice a rejoin still happens, in milliseconds.
   pub within_ms: u64,
   /// Rejoin DM and group calls only.
   pub dms_only:  bool,
   pub prevent:   Prevent,
}

/// The stored form: a JSON string holding three numbers, so snowflakes keep every digit.
#[must_use]
pub fn encode(last: Last) -> String {
   format!("\"{} {} {}\"", last.guild, last.channel, last.at)
}

/// Reads what `encode` wrote.
#[must_use]
pub fn decode(json: &str) -> Option<Last> {
   let text = json.trim().strip_prefix('"')?.strip_suffix('"')?;
   let mut parts = text.split(' ').map(str::parse::<u64>);
   let last = Last { guild: parts.next()?.ok()?, channel: parts.next()?.ok()?, at: parts.next()?.ok()? };
   (parts.next().is_none() && last.channel > 0).then_some(last)
}

/// Whether to rejoin `last` at `now`, with `others` people already in its channel
/// (none when the gateway has not said).
#[must_use]
pub fn should_rejoin(last: Last, now: u64, rules: Rules, others: Option<usize>) -> bool {
   let dm = last.guild == 0;
   if now.saturating_sub(last.at) > rules.within_ms || (rules.dms_only && !dm) {
      return false;
   }
   let guarded = match rules.prevent {
      Prevent::None => false,
      Prevent::Dms => dm,
      Prevent::Servers => !dm,
      Prevent::Both => true,
   };
   !guarded || others.is_none_or(|count| count > 0)
}

#[cfg(test)]
mod tests {
   use super::*;

   const LAST: Last = Last { guild: 1_234_567_890_123_456_789, channel: 987_654_321_098_765_432, at: 1_000_000 };
   const RULES: Rules = Rules { within_ms: 30_000, dms_only: false, prevent: Prevent::Both };

   #[test]
   fn round_trips() {
      assert_eq!(decode(&encode(LAST)), Some(LAST));
      assert_eq!(decode("\"0 5 7\""), Some(Last { guild: 0, channel: 5, at: 7 }));
   }

   #[test]
   fn rejects_junk() {
      assert_eq!(decode("5"), None);
      assert_eq!(decode("\"1 2\""), None);
      assert_eq!(decode("\"1 0 3\""), None);
      assert_eq!(decode("\"1 2 3 4\""), None);
   }

   #[test]
   fn honours_the_timeout() {
      assert!(should_rejoin(LAST, 1_030_000, RULES, Some(1)));
      assert!(!should_rejoin(LAST, 1_030_001, RULES, Some(1)));
   }

   #[test]
   fn dms_only() {
      let rules = Rules { dms_only: true, ..RULES };
      assert!(!should_rejoin(LAST, 1_000_000, rules, Some(1)));
      assert!(should_rejoin(Last { guild: 0, ..LAST }, 1_000_000, rules, Some(1)));
   }

   #[test]
   fn empty_calls_follow_the_prevent_choice() {
      let dm = Last { guild: 0, ..LAST };
      assert!(!should_rejoin(LAST, 1_000_000, RULES, Some(0)));
      assert!(should_rejoin(LAST, 1_000_000, RULES, None));
      assert!(should_rejoin(LAST, 1_000_000, Rules { prevent: Prevent::None, ..RULES }, Some(0)));
      assert!(should_rejoin(LAST, 1_000_000, Rules { prevent: Prevent::Dms, ..RULES }, Some(0)));
      assert!(!should_rejoin(dm, 1_000_000, Rules { prevent: Prevent::Dms, ..RULES }, Some(0)));
      assert!(should_rejoin(dm, 1_000_000, Rules { prevent: Prevent::Servers, ..RULES }, Some(0)));
   }
}
