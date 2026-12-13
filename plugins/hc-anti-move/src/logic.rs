//! Telling moves you made from moves done to you.

/// How long after your own voice change a move still counts as yours, in milliseconds.
pub const OWN_WINDOW_MS: u64 = 4_000;
/// At most this many trips back in `BURST_MS`, so a stubborn mover can't start a loop.
pub const BURST: usize = 3;
pub const BURST_MS: u64 = 60_000;

/// What to undo.
#[derive(Clone, Copy, Default)]
pub struct Rules {
   /// Undo being moved to another channel.
   pub moves:      bool,
   /// Undo being disconnected from voice.
   pub disconnect: bool,
}

/// The channel to go back to after your seat went from `old` to `new` (server and channel), or
/// none to leave it be. `own_at` is when you last changed voice yourself.
#[must_use]
pub fn back_to(old: Option<(u64, u64)>, new: Option<(u64, u64)>, own_at: Option<u64>, now: u64, rules: Rules) -> Option<(u64, u64)> {
   let old = old?;
   if own_at.is_some_and(|at| now.saturating_sub(at) <= OWN_WINDOW_MS) {
      return None;
   }
   match new {
      Some((_, channel)) if channel == old.1 => None,
      Some(_) if rules.moves => Some(old),
      None if rules.disconnect => Some(old),
      _ => None,
   }
}

/// Whether one more trip back fits the burst limit, given the times of earlier ones.
#[must_use]
pub fn room_for_trip(trips: &[u64], now: u64) -> bool {
   trips.iter().filter(|at| now.saturating_sub(**at) < BURST_MS).count() < BURST
}

/// The wait before going back, in milliseconds, kept inside 0 to 10000. This
/// is AntiDeco's pause before it reconnected, so a move you make yourself
/// during the wait wins over the trip back.
#[must_use]
pub fn delay_ms(seconds: f64) -> u32 {
   if seconds.is_finite() {
      ((seconds * 1000.0) as i64).clamp(0, 10_000) as u32
   } else {
      200
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   const BOTH: Rules = Rules { moves: true, disconnect: true };

   #[test]
   fn undoes_moves_by_others() {
      assert_eq!(back_to(Some((1, 10)), Some((1, 11)), None, 50_000, BOTH), Some((1, 10)));
      assert_eq!(back_to(Some((1, 10)), None, Some(1_000), 50_000, BOTH), Some((1, 10)));
   }

   #[test]
   fn leaves_own_moves() {
      assert_eq!(back_to(Some((1, 10)), Some((1, 11)), Some(49_000), 50_000, BOTH), None);
      assert_eq!(back_to(Some((1, 10)), None, Some(50_000), 50_000, BOTH), None);
   }

   #[test]
   fn follows_the_rules() {
      let moves = Rules { moves: true, disconnect: false };
      assert_eq!(back_to(Some((1, 10)), None, None, 9_000, moves), None);
      let kicks = Rules { moves: false, disconnect: true };
      assert_eq!(back_to(Some((1, 10)), Some((1, 11)), None, 9_000, kicks), None);
      assert_eq!(back_to(None, Some((1, 11)), None, 9_000, BOTH), None);
      assert_eq!(back_to(Some((1, 10)), Some((1, 10)), None, 9_000, BOTH), None);
   }

   #[test]
   fn waits() {
      assert_eq!(delay_ms(0.2), 200);
      assert_eq!(delay_ms(0.0), 0);
      assert_eq!(delay_ms(-1.0), 0);
      assert_eq!(delay_ms(30.0), 10_000);
      assert_eq!(delay_ms(f64::NAN), 200);
   }

   #[test]
   fn limits_bursts() {
      assert!(room_for_trip(&[], 100_000));
      assert!(!room_for_trip(&[90_000, 95_000, 99_000], 100_000));
      assert!(room_for_trip(&[10_000, 95_000, 99_000], 100_000));
   }
}
