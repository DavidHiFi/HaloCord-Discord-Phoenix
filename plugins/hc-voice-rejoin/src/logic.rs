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

/// Which calls are left alone once nobody else is in them.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Prevent {
   #[default]
   Never,
   Dms,
   Servers,
   Both,
}

/// When to rejoin.
#[derive(Clone, Copy, Default)]
pub struct Rules {
   /// How long after the last sighting a rejoin still happens, in milliseconds.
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

/// Whether `last` is recent enough at `now`, and of a kind that is rejoined.
#[must_use]
pub const fn in_time(last: Last, now: u64, rules: Rules) -> bool {
   (!rules.dms_only || last.guild == 0) && now.saturating_sub(last.at) <= rules.within_ms
}

/// Whether someone else must still be in `last` for a rejoin.
#[must_use]
pub const fn needs_others(last: Last, rules: Rules) -> bool {
   match rules.prevent {
      Prevent::Never => false,
      Prevent::Dms => last.guild == 0,
      Prevent::Servers => last.guild != 0,
      Prevent::Both => true,
   }
}

/// A seconds setting in milliseconds, kept between `low` and `high` seconds.
#[must_use]
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to a small range first")]
pub fn seconds(value: f64, low: f64, high: f64) -> u32 {
   let value = if value.is_finite() { value.clamp(low, high) } else { low };
   (value * 1_000.0) as u32
}

#[cfg(test)]
mod tests {
   use super::*;

   const LAST: Last = Last { guild: 1_234_567_890_123_456_789, channel: 987_654_321_098_765_432, at: 1_000_000 };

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
      let rules = Rules { within_ms: 60_000, ..Rules::default() };
      assert!(in_time(LAST, 1_050_000, rules));
      assert!(!in_time(LAST, 1_070_000, rules));
   }

   #[test]
   fn dms_only() {
      let rules = Rules { within_ms: 1_000, dms_only: true, ..Rules::default() };
      assert!(!in_time(LAST, 1_000_000, rules));
      assert!(in_time(Last { guild: 0, ..LAST }, 1_000_000, rules));
   }

   #[test]
   fn ended_calls_by_kind() {
      let dm = Last { guild: 0, ..LAST };
      let rule = |prevent| Rules { prevent, ..Rules::default() };
      assert!(!needs_others(dm, rule(Prevent::Never)) && !needs_others(LAST, rule(Prevent::Never)));
      assert!(needs_others(dm, rule(Prevent::Dms)) && !needs_others(LAST, rule(Prevent::Dms)));
      assert!(!needs_others(dm, rule(Prevent::Servers)) && needs_others(LAST, rule(Prevent::Servers)));
      assert!(needs_others(dm, rule(Prevent::Both)) && needs_others(LAST, rule(Prevent::Both)));
   }

   #[test]
   fn seconds_stay_in_range() {
      assert_eq!(seconds(2.0, 1.0, 10.0), 2_000);
      assert_eq!(seconds(0.0, 5.0, 120.0), 5_000);
      assert_eq!(seconds(f64::NAN, 5.0, 120.0), 5_000);
      assert_eq!(seconds(900.0, 5.0, 120.0), 120_000);
   }
}
