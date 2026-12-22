//! When Discord's idea of your voice state and your client's disagree.

/// Your own seat's flags: the channel, mute and deafen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags {
   pub channel:   u64,
   pub self_mute: bool,
   pub self_deaf: bool,
}

/// Whether what Discord last said about you (`server`) and what your client knows (`client`)
/// differ in mute or deafen while both put you in the same channel. A move or a leave in flight
/// is no mismatch.
#[must_use]
pub fn out_of_step(server: Option<Flags>, client: Option<Flags>) -> bool {
   match (server, client) {
      (Some(server), Some(client)) => server.channel == client.channel && (server.self_mute != client.self_mute || server.self_deaf != client.self_deaf),
      _ => false,
   }
}

/// Whether a fix may go out at `now`, the last one having gone at `last`.
#[must_use]
pub fn may_fix(last: Option<u64>, now: u64, cooldown_ms: u64) -> bool {
   last.is_none_or(|last| now.saturating_sub(last) >= cooldown_ms)
}

/// The cooldown setting in milliseconds, 5 seconds to 10 minutes.
#[must_use]
pub fn cooldown_ms(seconds: f64) -> u64 {
   if seconds.is_finite() { (seconds.clamp(5.0, 600.0) * 1000.0) as u64 } else { 15_000 }
}

/// The settle setting in milliseconds, 1 to 30 seconds.
#[must_use]
pub fn settle_ms(seconds: f64) -> u32 {
   if seconds.is_finite() { (seconds.clamp(1.0, 30.0) * 1000.0) as u32 } else { 2_000 }
}

#[cfg(test)]
mod tests {
   use super::*;

   const fn flags(channel: u64, self_mute: bool, self_deaf: bool) -> Option<Flags> {
      Some(Flags { channel, self_mute, self_deaf })
   }

   #[test]
   fn a_flag_that_differs_is_out_of_step() {
      assert!(out_of_step(flags(1, true, false), flags(1, false, false)));
      assert!(out_of_step(flags(1, false, true), flags(1, false, false)));
      assert!(!out_of_step(flags(1, true, true), flags(1, true, true)));
   }

   #[test]
   fn moves_and_leaves_are_never_out_of_step() {
      assert!(!out_of_step(flags(1, true, false), flags(2, false, false)));
      assert!(!out_of_step(None, flags(2, false, false)));
      assert!(!out_of_step(flags(1, true, false), None));
   }

   #[test]
   fn fixes_wait_out_the_cooldown() {
      assert!(may_fix(None, 0, 15_000));
      assert!(!may_fix(Some(10_000), 24_999, 15_000));
      assert!(may_fix(Some(10_000), 25_000, 15_000));
   }

   #[test]
   fn settings_stay_in_range() {
      assert_eq!(cooldown_ms(15.0), 15_000);
      assert_eq!(cooldown_ms(1.0), 5_000);
      assert_eq!(cooldown_ms(f64::NAN), 15_000);
      assert_eq!(settle_ms(0.0), 1_000);
      assert_eq!(settle_ms(99.0), 30_000);
      assert_eq!(settle_ms(f64::INFINITY), 2_000);
   }
}
