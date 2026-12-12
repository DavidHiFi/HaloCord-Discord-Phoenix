//! Which channels have someone typing, and when each mark runs out.

use std::collections::HashMap;

/// The most channels remembered; the mark that runs out first goes when full.
pub const MAX_CHANNELS: usize = 64;

/// Typing marks by channel, each kept until a time in milliseconds.
#[derive(Default)]
pub struct Typing {
   until: HashMap<u64, u64>,
}

impl Typing {
   /// Keeps `channel` marked until `expires` and tells whether the mark
   /// changed.
   pub fn mark(&mut self, channel: u64, expires: u64) -> bool {
      if channel == 0 || expires == 0 {
         return false;
      }
      if self.until.len() >= MAX_CHANNELS
         && !self.until.contains_key(&channel)
         && let Some((&oldest, _)) = self.until.iter().min_by_key(|&(_, &at)| at)
      {
         self.until.remove(&oldest);
      }
      self.until.insert(channel, expires) != Some(expires)
   }

   /// Drops every mark that is past `now` and tells whether any went.
   pub fn expire(&mut self, now: u64) -> bool {
      let before = self.until.len();
      self.until.retain(|_, at| *at > now);
      self.until.len() != before
   }

   /// Drops `channel`'s mark when it is past `now` and tells whether it went.
   pub fn settle(&mut self, channel: u64, now: u64) -> bool {
      if self.until.get(&channel).is_some_and(|&at| at <= now) {
         self.until.remove(&channel);
         return true;
      }
      false
   }

   /// Whether anyone is still typing at `now`, dropping stale marks.
   pub fn active(&mut self, now: u64) -> bool {
      self.expire(now);
      !self.until.is_empty()
   }
}

#[cfg(test)]
mod tests {
   use super::{
      MAX_CHANNELS,
      Typing,
   };

   #[test]
   fn a_mark_lasts_until_its_time() {
      let mut typing = Typing::default();
      assert!(typing.mark(10, 1_000));
      assert!(typing.active(999));
      assert!(!typing.active(1_000));
   }

   #[test]
   fn marking_again_only_counts_when_it_changes() {
      let mut typing = Typing::default();
      assert!(typing.mark(10, 1_000));
      assert!(!typing.mark(10, 1_000));
      assert!(typing.mark(10, 2_000));
      assert_eq!(typing.until.get(&10), Some(&2_000));
   }

   #[test]
   fn settling_drops_only_the_channel_that_ran_out() {
      let mut typing = Typing::default();
      typing.mark(10, 1_000);
      typing.mark(11, 5_000);
      assert!(!typing.settle(10, 999));
      assert!(typing.settle(10, 1_000));
      assert_eq!(typing.until.len(), 1);
      assert!(typing.until.contains_key(&11));
   }

   #[test]
   fn a_zero_channel_is_never_marked() {
      let mut typing = Typing::default();
      assert!(!typing.mark(0, 1_000));
      assert!(!typing.active(0));
   }

   #[test]
   fn the_list_is_capped_by_dropping_the_soonest_to_run_out() {
      let mut typing = Typing::default();
      for channel in 1..=MAX_CHANNELS as u64 {
         assert!(typing.mark(channel, channel * 100));
      }
      assert!(typing.mark(999, 999_999));
      assert_eq!(typing.until.len(), MAX_CHANNELS);
      assert!(!typing.until.contains_key(&1));
      assert!(typing.until.contains_key(&999));
   }
}
