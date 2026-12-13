//! Who in the voice channel looks muted or deafened but is still talking. Kept to std so it runs
//! under plain `rustc --test`.

use std::collections::HashMap;

/// After someone mutes, their speaking flag can stay on for a moment, so samples this soon after
/// the mute never count.
pub const GRACE_MS: u64 = 2000;
/// Separate bursts of talk needed while muted. A flag stuck on from before the mute is one long
/// run with no new start, so it never reaches this.
pub const ONSETS: u32 = 2;
/// The fewest and most speaking samples the setting may ask for.
pub const SAMPLES_RANGE: (f64, f64) = (3.0, 40.0);

/// How someone fakes their voice state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fake {
   /// Shown as muted, still talking.
   Muted,
   /// Shown as deafened, still talking.
   Deafened,
}

/// One person in the channel at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
   pub user:     u64,
   pub speaking: bool,
   pub muted:    bool,
   pub deafened: bool,
}

/// What one step changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
   /// People marked for the first time since they muted.
   pub marked:  Vec<(u64, Fake)>,
   /// People whose mark went away: they left or really unmuted.
   pub cleared: Vec<u64>,
}

#[derive(Default)]
struct Person {
   /// When the current mute or deafen started.
   hidden_since: Option<u64>,
   was_speaking: bool,
   samples:      u32,
   onsets:       u32,
   mark:         Option<Fake>,
   /// Not marked until they unmute or leave, for example because they are muted on this device.
   excused:      bool,
}

/// Everyone seen in the channel and how sure the detector is about each.
#[derive(Default)]
pub struct Tracker {
   people: HashMap<u64, Person>,
}

/// The speaking-samples setting, kept inside its range.
#[must_use]
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to a small range first")]
pub fn samples(setting: f64) -> u32 {
   let (low, high) = SAMPLES_RANGE;
   if setting.is_finite() { setting.round().clamp(low, high) as u32 } else { 8 }
}

impl Tracker {
   /// Takes one look at the channel at `now` ms. `me` is never marked. `needed` is how many
   /// speaking samples while muted mark someone.
   pub fn step(&mut self, seen: &[Sample], me: Option<u64>, now: u64, needed: u32) -> Changes {
      let mut changes = Changes::default();
      let gone: Vec<u64> = self
         .people
         .keys()
         .filter(|user| !seen.iter().any(|sample| sample.user == **user && Some(sample.user) != me))
         .copied()
         .collect();
      for user in gone {
         if self.people.remove(&user).and_then(|person| person.mark).is_some() {
            changes.cleared.push(user);
         }
      }
      for sample in seen.iter().filter(|sample| Some(sample.user) != me) {
         let person = self.people.entry(sample.user).or_default();
         if !sample.muted && !sample.deafened {
            if person.mark.is_some() {
               changes.cleared.push(sample.user);
            }
            *person = Person { was_speaking: sample.speaking, ..Person::default() };
            continue;
         }
         let Some(since) = person.hidden_since else {
            person.hidden_since = Some(now);
            person.was_speaking = sample.speaking;
            continue;
         };
         let counts = now.saturating_sub(since) >= GRACE_MS;
         if counts && sample.speaking {
            person.samples = person.samples.saturating_add(1);
            if !person.was_speaking {
               person.onsets = person.onsets.saturating_add(1);
            }
         }
         person.was_speaking = sample.speaking;
         if person.mark.is_none()
            && !person.excused
            && person.samples >= needed.max(1)
            && person.onsets >= ONSETS
         {
            let fake = if sample.deafened { Fake::Deafened } else { Fake::Muted };
            person.mark = Some(fake);
            changes.marked.push((sample.user, fake));
         }
      }
      changes
   }

   /// Drops `user`'s mark and keeps it off until they unmute or leave.
   pub fn excuse(&mut self, user: u64) {
      if let Some(person) = self.people.get_mut(&user) {
         person.mark = None;
         person.excused = true;
      }
   }

   /// Forgets everyone, giving back who was marked.
   pub fn clear(&mut self) -> Vec<u64> {
      let mut marked: Vec<u64> =
         self.people.drain().filter(|(_, person)| person.mark.is_some()).map(|(user, _)| user).collect();
      marked.sort_unstable();
      marked
   }

   /// `user`'s mark, if any.
   #[must_use]
   pub fn mark(&self, user: u64) -> Option<Fake> {
      self.people.get(&user).and_then(|person| person.mark)
   }

   /// Everyone marked now, by user id.
   #[must_use]
   pub fn marked(&self) -> Vec<(u64, Fake)> {
      let mut marked: Vec<(u64, Fake)> = self
         .people
         .iter()
         .filter_map(|(user, person)| person.mark.map(|fake| (*user, fake)))
         .collect();
      marked.sort_unstable_by_key(|(user, _)| *user);
      marked
   }
}

/// The toast for someone just marked.
#[must_use]
pub fn notice(name: &str, fake: Fake) -> String {
   match fake {
      Fake::Muted => format!("{name} shows as muted but is talking"),
      Fake::Deafened => format!("{name} shows as deafened but is talking"),
   }
}

/// The command's answer: who is marked now.
#[must_use]
pub fn listing(marked: &[(String, Fake)]) -> String {
   if marked.is_empty() {
      return "Nobody in your voice channel is faking their mute right now".to_owned();
   }
   let lines: Vec<String> = marked.iter().map(|(name, fake)| format!("- {}", notice(name, *fake))).collect();
   format!("Marked now:\n{}", lines.join("\n"))
}

#[cfg(test)]
mod tests {
   use super::*;

   const ME: u64 = 1;
   const ANN: u64 = 2;
   const BEN: u64 = 3;

   fn muted(user: u64, speaking: bool) -> Sample {
      Sample { user, speaking, muted: true, deafened: false }
   }

   fn open(user: u64, speaking: bool) -> Sample {
      Sample { user, speaking, muted: false, deafened: false }
   }

   /// Feeds `pattern` for `user` one sample every 250 ms from `start`, returning every change.
   fn feed(tracker: &mut Tracker, start: u64, pattern: &[Sample]) -> Changes {
      let mut all = Changes::default();
      for (index, sample) in pattern.iter().enumerate() {
         let changes = tracker.step(&[*sample], Some(ME), start + index as u64 * 250, 4);
         all.marked.extend(changes.marked);
         all.cleared.extend(changes.cleared);
      }
      all
   }

   /// Muted from the first sample, quiet through the grace, then talking in bursts.
   fn talking_while_muted(user: u64) -> Vec<Sample> {
      let mut pattern = vec![muted(user, false); 9];
      for _ in 0..3 {
         pattern.extend([muted(user, true), muted(user, true), muted(user, false)]);
      }
      pattern
   }

   #[test]
   fn talking_in_bursts_while_muted_is_marked_once() {
      let mut tracker = Tracker::default();
      let changes = feed(&mut tracker, 0, &talking_while_muted(ANN));
      assert_eq!(changes.marked, vec![(ANN, Fake::Muted)]);
      assert_eq!(tracker.mark(ANN), Some(Fake::Muted));
   }

   #[test]
   fn deafened_talker_is_marked_as_deafened() {
      let mut tracker = Tracker::default();
      let pattern: Vec<Sample> = talking_while_muted(ANN)
         .into_iter()
         .map(|sample| Sample { deafened: true, ..sample })
         .collect();
      let changes = feed(&mut tracker, 0, &pattern);
      assert_eq!(changes.marked, vec![(ANN, Fake::Deafened)]);
   }

   #[test]
   fn stale_flag_stuck_on_after_mute_is_not_marked() {
      let mut tracker = Tracker::default();
      let mut pattern = vec![open(ANN, true)];
      pattern.extend(vec![muted(ANN, true); 40]);
      let changes = feed(&mut tracker, 0, &pattern);
      assert!(changes.marked.is_empty());
   }

   #[test]
   fn talking_only_inside_the_grace_is_not_marked() {
      let mut tracker = Tracker::default();
      let mut pattern = vec![muted(ANN, false)];
      for _ in 0..2 {
         pattern.extend([muted(ANN, true), muted(ANN, true), muted(ANN, false)]);
      }
      pattern.extend(vec![muted(ANN, false); 20]);
      let changes = feed(&mut tracker, 0, &pattern);
      assert!(changes.marked.is_empty());
   }

   #[test]
   fn one_short_burst_is_not_enough() {
      let mut tracker = Tracker::default();
      let mut pattern = vec![muted(ANN, false); 9];
      pattern.extend(vec![muted(ANN, true); 10]);
      let changes = feed(&mut tracker, 0, &pattern);
      assert!(changes.marked.is_empty());
   }

   #[test]
   fn unmuting_clears_the_mark_and_starts_over() {
      let mut tracker = Tracker::default();
      feed(&mut tracker, 0, &talking_while_muted(ANN));
      let changes = tracker.step(&[open(ANN, true)], Some(ME), 100_000, 4);
      assert_eq!(changes.cleared, vec![ANN]);
      assert_eq!(tracker.mark(ANN), None);
      let changes = feed(&mut tracker, 200_000, &[muted(ANN, true), muted(ANN, true)]);
      assert!(changes.marked.is_empty());
   }

   #[test]
   fn leaving_clears_the_mark() {
      let mut tracker = Tracker::default();
      feed(&mut tracker, 0, &talking_while_muted(ANN));
      let changes = tracker.step(&[open(BEN, false)], Some(ME), 100_000, 4);
      assert_eq!(changes.cleared, vec![ANN]);
      assert!(tracker.marked().is_empty());
   }

   #[test]
   fn the_account_itself_is_never_marked() {
      let mut tracker = Tracker::default();
      let changes = feed(&mut tracker, 0, &talking_while_muted(ME));
      assert!(changes.marked.is_empty());
      assert!(tracker.marked().is_empty());
   }

   #[test]
   fn an_excused_person_stays_unmarked_until_they_unmute() {
      let mut tracker = Tracker::default();
      feed(&mut tracker, 0, &talking_while_muted(ANN));
      tracker.excuse(ANN);
      assert_eq!(tracker.mark(ANN), None);
      let changes = feed(&mut tracker, 10_000, &talking_while_muted(ANN));
      assert!(changes.marked.is_empty());
      tracker.step(&[open(ANN, false)], Some(ME), 20_000, 4);
      let changes = feed(&mut tracker, 30_000, &talking_while_muted(ANN));
      assert_eq!(changes.marked, vec![(ANN, Fake::Muted)]);
   }

   #[test]
   fn clear_gives_back_who_was_marked() {
      let mut tracker = Tracker::default();
      feed(&mut tracker, 0, &talking_while_muted(ANN));
      tracker.step(&[muted(ANN, false), open(BEN, false)], Some(ME), 50_000, 4);
      assert_eq!(tracker.clear(), vec![ANN]);
      assert!(tracker.marked().is_empty());
   }

   #[test]
   fn samples_setting_is_clamped() {
      assert_eq!(samples(8.0), 8);
      assert_eq!(samples(1.0), 3);
      assert_eq!(samples(500.0), 40);
      assert_eq!(samples(f64::NAN), 8);
   }

   #[test]
   fn listing_reads_plainly() {
      assert!(listing(&[]).starts_with("Nobody"));
      let text = listing(&[("Ann".to_owned(), Fake::Deafened)]);
      assert_eq!(text, "Marked now:\n- Ann shows as deafened but is talking");
   }
}
