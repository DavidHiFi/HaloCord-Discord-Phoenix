//! Spotting when most of your channel has moved somewhere else, as the
//! original FollowMajority counts it.

use std::collections::HashMap;

/// Fewest people the group must hold before following is considered.
pub const MIN_OTHERS: usize = 2;
/// How long a move still counts towards the tally, in milliseconds.
pub const MIGRATION_WINDOW: u64 = 120_000;
/// Quiet time after following, in milliseconds.
pub const COOLDOWN: u64 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Where {
   Here,
   Moved { channel: u64, since: u64 },
}

/// The people who share your channel, and where those who left went.
#[derive(Default)]
pub struct Crew(HashMap<u64, Where>);

impl Crew {
   /// Starts over with everyone now in your channel.
   pub fn rebuild(&mut self, here: impl IntoIterator<Item = u64>) {
      self.0.clear();
      self.0.extend(here.into_iter().map(|user| (user, Where::Here)));
   }

   pub fn clear(&mut self) {
      self.0.clear();
   }

   /// One person's new seat: back with you, moved elsewhere, or out of voice.
   pub fn update(&mut self, user: u64, channel: Option<u64>, mine: u64, now: u64) {
      match channel {
         Some(channel) if channel == mine => {
            self.0.insert(user, Where::Here);
         },
         Some(channel) => {
            if let Some(place) = self.0.get_mut(&user) {
               *place = Where::Moved { channel, since: now };
            }
         },
         None => {
            self.0.remove(&user);
         },
      }
   }

   /// The channel to follow to, when at least `threshold` percent of the group
   /// moved there within the window.
   pub fn target(&mut self, now: u64, threshold: f64) -> Option<u64> {
      self.0.retain(|_, place| match place {
         Where::Here => true,
         Where::Moved { since, .. } => now.saturating_sub(*since) <= MIGRATION_WINDOW,
      });
      let total = self.0.len();
      if total < MIN_OTHERS {
         return None;
      }
      let mut tally: HashMap<u64, usize> = HashMap::new();
      for place in self.0.values() {
         if let Where::Moved { channel, .. } = place {
            *tally.entry(*channel).or_default() += 1;
         }
      }
      let (channel, count) = tally
         .into_iter()
         .max_by_key(|(channel, count)| (*count, std::cmp::Reverse(*channel)))?;
      #[expect(clippy::cast_precision_loss, reason = "head counts")]
      let share = count as f64 / total as f64;
      (share >= threshold / 100.0).then_some(channel)
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn follows_most() {
      let mut crew = Crew::default();
      crew.rebuild([10, 11, 12, 13]);
      crew.update(10, Some(2), 1, 0);
      crew.update(11, Some(2), 1, 0);
      assert_eq!(crew.target(0, 75.0), None);
      crew.update(12, Some(2), 1, 0);
      assert_eq!(crew.target(0, 75.0), Some(2));
   }

   #[test]
   fn leavers_drop_out() {
      let mut crew = Crew::default();
      crew.rebuild([10, 11, 12]);
      crew.update(10, Some(2), 1, 0);
      crew.update(11, Some(2), 1, 0);
      crew.update(12, None, 1, 0);
      assert_eq!(crew.target(0, 100.0), Some(2));
   }

   #[test]
   fn needs_two_people() {
      let mut crew = Crew::default();
      crew.rebuild([10]);
      crew.update(10, Some(2), 1, 0);
      assert_eq!(crew.target(0, 50.0), None);
   }

   #[test]
   fn old_moves_expire() {
      let mut crew = Crew::default();
      crew.rebuild([10, 11]);
      crew.update(10, Some(2), 1, 0);
      crew.update(11, Some(2), 1, MIGRATION_WINDOW + 5);
      assert_eq!(crew.target(MIGRATION_WINDOW + 10, 75.0), None);
   }

   #[test]
   fn strangers_are_not_tracked() {
      let mut crew = Crew::default();
      crew.rebuild([10, 11]);
      crew.update(99, Some(2), 1, 0);
      crew.update(10, Some(2), 1, 0);
      assert_eq!(crew.target(0, 75.0), None);
   }
}
