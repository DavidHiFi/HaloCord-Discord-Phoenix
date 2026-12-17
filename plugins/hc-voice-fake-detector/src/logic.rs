//! Who in the voice channel looks muted or deafened but is still talking. Kept to std so it runs
//! under plain `rustc --test`.

use std::collections::HashMap;

/// After someone mutes, their speaking flag can stay on for a moment, so samples this soon after
/// the mute never count.
pub const GRACE_MS: u64 = 1500;
/// How long a shown camera may go without sending video before it counts as fake.
pub const VIDEO_MS: u64 = 10_000;
/// How often an unresolved camera is looked at again.
const VIDEO_AGAIN_MS: u64 = 5_000;
/// Separate bursts of talk needed while muted. A flag stuck on from before the mute is one long
/// run with no new start, so it never reaches this.
pub const ONSETS: u32 = 2;
/// The fewest and most speaking samples the setting may ask for.
pub const SAMPLES_RANGE: (f64, f64) = (3.0, 40.0);

/// How someone fakes their voice state. Empty when they don't.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fake {
   /// Shown as muted, still talking.
   pub mute:  bool,
   /// Shown as deafened, still talking.
   pub deaf:  bool,
   /// Shows a camera that sends nothing.
   pub video: bool,
}

impl Fake {
   const fn any(self) -> bool {
      self.mute || self.deaf || self.video
   }

   /// The original's words for it.
   #[must_use]
   pub const fn label(self) -> &'static str {
      match (self.mute, self.deaf, self.video) {
         (true, true, _) => "Faking mute & deafen",
         (_, true, _) => "Faking deafen",
         (true, ..) => "Faking mute",
         (_, _, true) => "Faking camera",
         _ => "Faking voice state",
      }
   }
}

/// One person in the channel at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
   pub user:     u64,
   pub speaking: bool,
   pub muted:    bool,
   pub deafened: bool,
   pub video:    bool,
}

/// What one step changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
   /// People marked for the first time since they muted.
   pub marked:  Vec<(u64, Fake)>,
   /// People whose mark went away or changed: they left, really unmuted, or fake less than before.
   pub cleared: Vec<u64>,
}

#[derive(Default)]
struct Person {
   /// When the current mute or deafen started.
   hidden_since: Option<u64>,
   was_speaking: bool,
   samples:      u32,
   onsets:       u32,
   mark:         Fake,
   /// When the current camera started, and when it is next worth a look.
   video_since:  Option<u64>,
   video_next:   u64,
   /// Not marked until they unmute or leave, for example because they are muted on this device.
   excused:      bool,
}

/// Everyone seen in the channel and how sure the detector is about each.
#[derive(Default)]
pub struct Tracker {
   people:      HashMap<u64, Person>,
   /// Some camera in this channel really arrived, so incoming video works here.
   video_works: bool,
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
         if self.people.remove(&user).is_some_and(|person| person.mark.any()) {
            changes.cleared.push(user);
         }
      }
      for sample in seen.iter().filter(|sample| Some(sample.user) != me) {
         let person = self.people.entry(sample.user).or_default();
         if sample.video {
            if person.video_since.is_none() {
               person.video_since = Some(now);
               person.video_next = now + VIDEO_MS;
            }
         } else {
            person.video_since = None;
            if std::mem::take(&mut person.mark.video) {
               changes.cleared.push(sample.user);
            }
         }
         if !sample.muted && !sample.deafened {
            let before = person.mark;
            *person = Person {
               was_speaking: sample.speaking,
               mark: Fake { mute: false, deaf: false, ..before },
               video_since: person.video_since,
               video_next: person.video_next,
               ..Person::default()
            };
            if before != person.mark {
               changes.cleared.push(sample.user);
            }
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
         let caught = person.mark.mute || person.mark.deaf;
         let now_fake = Fake { mute: sample.muted, deaf: sample.deafened, ..person.mark };
         if caught {
            // Someone who drops one of the two keeps the mark for the other.
            if person.mark != now_fake {
               person.mark = now_fake;
               changes.cleared.push(sample.user);
            }
         } else if !person.excused && person.samples >= needed.max(1) && person.onsets >= ONSETS {
            let first = !person.mark.any();
            person.mark = now_fake;
            if first {
               changes.marked.push((sample.user, now_fake));
            } else {
               changes.cleared.push(sample.user);
            }
         }
      }
      changes
   }

   /// Whether some shown camera is due a look at `now`. Asking puts off the next look.
   pub fn cameras_due(&mut self, now: u64) -> bool {
      let mut due = false;
      for person in self.people.values_mut() {
         if person.video_since.is_some() && now >= person.video_next {
            person.video_next = now + VIDEO_AGAIN_MS;
            due = true;
         }
      }
      due
   }

   /// Takes who really sends video now. Nobody is judged until some camera has arrived, because
   /// with incoming video off nobody's would.
   pub fn cameras(&mut self, real: &[u64], now: u64) -> Changes {
      let mut changes = Changes::default();
      self.video_works |= !real.is_empty();
      if !self.video_works {
         return changes;
      }
      for (user, person) in &mut self.people {
         let Some(since) = person.video_since else { continue };
         let fake = now.saturating_sub(since) >= VIDEO_MS && !real.contains(user);
         if fake == person.mark.video {
            continue;
         }
         let first = !person.mark.any();
         person.mark.video = fake;
         if fake && first {
            changes.marked.push((*user, person.mark));
         } else {
            changes.cleared.push(*user);
         }
      }
      changes
   }

   /// Drops `user`'s mark and keeps it off until they unmute or leave.
   pub fn excuse(&mut self, user: u64) {
      if let Some(person) = self.people.get_mut(&user) {
         person.mark = Fake::default();
         person.excused = true;
      }
   }

   /// Forgets everyone, giving back who was marked.
   pub fn clear(&mut self) -> Vec<u64> {
      let mut marked: Vec<u64> =
         self.people.drain().filter(|(_, person)| person.mark.any()).map(|(user, _)| user).collect();
      self.video_works = false;
      marked.sort_unstable();
      marked
   }

   /// `user`'s mark, if any.
   #[must_use]
   pub fn mark(&self, user: u64) -> Option<Fake> {
      self.people.get(&user).map(|person| person.mark).filter(|mark| mark.any())
   }

   /// Everyone marked now, by user id.
   #[must_use]
   pub fn marked(&self) -> Vec<(u64, Fake)> {
      let mut marked: Vec<(u64, Fake)> = self
         .people
         .iter()
         .filter_map(|(user, person)| person.mark.any().then_some((*user, person.mark)))
         .collect();
      marked.sort_unstable_by_key(|(user, _)| *user);
      marked
   }
}

/// The notification's text for someone just marked.
#[must_use]
pub fn notice(name: &str, fake: Fake) -> String {
   let label = fake.label().to_lowercase();
   if fake.mute || fake.deaf {
      format!("{name} is {label} but still talking.")
   } else {
      format!("{name} is {label}.")
   }
}

/// The user id in a media stats group's subtitle, like `user 123 · SSRC 9`.
#[must_use]
pub fn subtitle_user(subtitle: &str) -> Option<u64> {
   subtitle.strip_prefix("user ")?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// The command's answer: who is marked now.
#[must_use]
pub fn listing(marked: &[(String, Fake)]) -> String {
   if marked.is_empty() {
      return "Nobody in your voice channel is faking right now".to_owned();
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
      Sample { user, speaking, muted: true, deafened: false, video: false }
   }

   fn open(user: u64, speaking: bool) -> Sample {
      Sample { user, speaking, muted: false, deafened: false, video: false }
   }

   const MUTE: Fake = Fake { mute: true, deaf: false, video: false };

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
      assert_eq!(changes.marked, vec![(ANN, MUTE)]);
      assert_eq!(tracker.mark(ANN), Some(MUTE));
   }

   #[test]
   fn deafened_talker_is_marked_as_deafened() {
      let mut tracker = Tracker::default();
      let pattern: Vec<Sample> = talking_while_muted(ANN)
         .into_iter()
         .map(|sample| Sample { deafened: true, ..sample })
         .collect();
      let changes = feed(&mut tracker, 0, &pattern);
      assert_eq!(changes.marked, vec![(ANN, Fake { deaf: true, ..MUTE })]);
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
      assert_eq!(changes.marked, vec![(ANN, MUTE)]);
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
      let text = listing(&[("Ann".to_owned(), Fake { deaf: true, ..Fake::default() })]);
      assert_eq!(text, "Marked now:\n- Ann is faking deafen but still talking.");
   }

   fn camera(user: u64) -> Sample {
      Sample { video: true, ..open(user, false) }
   }

   #[test]
   fn a_camera_that_sends_nothing_is_marked_once_video_works() {
      let mut tracker = Tracker::default();
      let both = [camera(ANN), camera(BEN)];
      tracker.step(&both, Some(ME), 0, 4);
      assert!(!tracker.cameras_due(9_000));
      assert!(tracker.cameras_due(10_000) && !tracker.cameras_due(10_000));
      assert_eq!(tracker.cameras(&[], 10_000), Changes::default());
      let changes = tracker.cameras(&[BEN], 15_000);
      assert_eq!(changes.marked, vec![(ANN, Fake { video: true, ..Fake::default() })]);
      assert_eq!(tracker.mark(BEN), None);
      assert_eq!(tracker.cameras(&[ANN, BEN], 20_000).cleared, vec![ANN]);
      assert_eq!(tracker.mark(ANN), None);
   }

   #[test]
   fn turning_the_camera_off_clears_its_mark() {
      let mut tracker = Tracker::default();
      tracker.step(&[camera(ANN), camera(BEN)], Some(ME), 0, 4);
      tracker.cameras(&[BEN], 11_000);
      assert_eq!(tracker.step(&[open(ANN, false)], Some(ME), 12_000, 4).cleared.len(), 1);
      assert_eq!(tracker.mark(ANN), None);
   }

   #[test]
   fn undeafening_keeps_the_mute_mark() {
      let mut tracker = Tracker::default();
      let deaf: Vec<Sample> =
         talking_while_muted(ANN).into_iter().map(|sample| Sample { deafened: true, ..sample }).collect();
      feed(&mut tracker, 0, &deaf);
      assert_eq!(tracker.step(&[muted(ANN, false)], Some(ME), 50_000, 4).cleared, vec![ANN]);
      assert_eq!(tracker.mark(ANN), Some(MUTE));
   }

   #[test]
   fn words_match_the_original() {
      assert_eq!(notice("Ann", Fake { deaf: true, ..MUTE }), "Ann is faking mute & deafen but still talking.");
      assert_eq!(notice("Ann", Fake { video: true, ..Fake::default() }), "Ann is faking camera.");
      assert_eq!(subtitle_user("user 42 · SSRC 9"), Some(42));
      assert_eq!(subtitle_user("SSRC 9"), None);
   }
}
