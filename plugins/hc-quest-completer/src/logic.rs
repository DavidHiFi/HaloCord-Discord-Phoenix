//! Quest timing, task choice and alert sounds, kept apart from the host so they
//! test on a PC.

/// Seconds a video quest may finish early, as Questify allows.
pub const VIDEO_LEEWAY: f64 = 24.0;
/// The longest wait between two play heartbeats.
pub const MAX_HEARTBEAT_MS: u64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
   Watch,
   Play,
}

/// Task types in the order a quest's task is picked.
pub const TASK_ORDER: [&str; 7] = [
   "WATCH_VIDEO",
   "WATCH_VIDEO_ON_MOBILE",
   "PLAY_ON_DESKTOP",
   "PLAY_ON_XBOX",
   "PLAY_ON_PLAYSTATION",
   "PLAY_ACTIVITY",
   "ACHIEVEMENT_IN_ACTIVITY",
];

pub fn kind(task: &str) -> Option<Kind> {
   match task {
      "WATCH_VIDEO" | "WATCH_VIDEO_ON_MOBILE" => Some(Kind::Watch),
      "PLAY_ON_DESKTOP"
      | "PLAY_ON_XBOX"
      | "PLAY_ON_PLAYSTATION"
      | "PLAY_ACTIVITY"
      | "ACHIEVEMENT_IN_ACTIVITY" => Some(Kind::Play),
      _ => None,
   }
}

/// How long a remembered quest list still counts when spotting a hidden one.
pub const WATCH_MS: u64 = 24 * 60 * 60 * 1000;

/// Ids in a text setting: commas, spaces and new lines all separate them.
pub fn listed_ids(text: &str) -> Vec<u64> {
   text.split(|c: char| c == ',' || c.is_whitespace())
      .filter(|part| !part.is_empty())
      .filter_map(|part| part.parse().ok())
      .collect()
}

/// Whether `id` is one of the quest ids in a text setting.
pub fn skipped(text: &str, id: u64) -> bool {
   listed_ids(text).contains(&id)
}

/// Ids of quests still worth finishing: not completed, claimed or expired.
pub fn worrying(quests: impl IntoIterator<Item = (u64, bool)>) -> Vec<u64> {
   quests
      .into_iter()
      .filter_map(|(id, done)| (!done).then_some(id))
      .collect()
}

/// Ids that were running but are not in the list just read.
pub fn missing_ids(running: &[u64], listed: &[u64]) -> Vec<u64> {
   running
      .iter()
      .copied()
      .filter(|id| !listed.contains(id))
      .collect()
}

/// The remembered list, as `when,id,id` in milliseconds.
pub fn watch_text(now_ms: u64, ids: &[u64]) -> String {
   if ids.is_empty() {
      return format!("{now_ms},");
   }
   format!("{now_ms},{}", id_text(ids))
}

/// The time and ids in a remembered list; an unreadable one counts as empty.
pub fn watch_ids(text: &str) -> (u64, Vec<u64>) {
   let mut parts = text.split(',');
   let when = parts.next().and_then(|at| at.parse().ok()).unwrap_or(0);
   (when, parts.filter_map(|id| id.parse().ok()).collect())
}

/// Whether an empty quest list most likely means another quest plugin's Hide
/// setting, and what to remember next. `listed` is the size of the list just
/// read, `worrying` its ids still worth finishing.
pub fn hidden_warning(stored: &str, now_ms: u64, listed: usize, worrying: &[u64]) -> (bool, String) {
   if listed > 0 {
      return (false, watch_text(now_ms, worrying));
   }
   let (when, ids) = watch_ids(stored);
   if ids.is_empty() || now_ms.saturating_sub(when) > WATCH_MS {
      return (false, watch_text(now_ms, &[]));
   }
   (true, watch_text(now_ms, &[]))
}

/// Whether to claim a finished quest's reward now: the setting is on, the
/// quest is complete, not claimed, and its reward was not tried before.
pub fn should_claim(on: bool, completed: bool, claimed: bool, tried: bool) -> bool {
   on && completed && !claimed && !tried
}

/// Wait before another try at a request: Discord's own wait when it answered
/// 429 with one, 30 seconds on a 429 without, 2.5 seconds otherwise. Zero
/// means stop, after three tries.
pub fn retry_wait_ms(status: u16, attempt: u32, retry_after: Option<f64>) -> u64 {
   if attempt >= 3 {
      return 0;
   }
   if status == 429 {
      #[expect(
         clippy::cast_possible_truncation,
         clippy::cast_sign_loss,
         reason = "clamped to a minute and a half"
      )]
      let wait = retry_after.map_or(30_000, |seconds| (seconds * 1000.0) as u64);
      return wait.clamp(1_000, 600_000) + 250;
   }
   2_500
}

/// Whether a notice happens: only when it is wanted and notices are not muted.
pub fn notice(muted: bool, wanted: bool) -> bool {
   !muted && wanted
}

/// The first task in `present` this plugin may do, given which types are
/// switched on.
pub fn pick<'a>(present: &[&'a str], enabled: impl Fn(&str) -> bool) -> Option<&'a str> {
   TASK_ORDER.iter().find_map(|ty| {
      present
         .iter()
         .copied()
         .find(|have| have == ty && enabled(have))
   })
}

/// Small random source for the report spacing, seeded from the clock.
pub struct Rng(u64);

impl Rng {
   pub const fn new(seed: u64) -> Self {
      Self(seed | 1)
   }

   fn next(&mut self) -> u64 {
      let mut x = self.0;
      x ^= x << 13;
      x ^= x >> 7;
      x ^= x << 17;
      self.0 = x;
      x
   }

   #[expect(clippy::cast_precision_loss, reason = "53 random bits are plenty")]
   pub fn between(&mut self, low: f64, high: f64) -> f64 {
      let unit = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
      low + unit * (high - low)
   }
}

/// One video quest's progress, ticked once a second like a player would.
#[derive(Debug)]
pub struct Video {
   pub report_target: f64,
   pub finish_at:     f64,
   pub shown:         f64,
   pub reported:      f64,
   speed:             f64,
   next_report:       f64,
   started:           bool,
}

impl Video {
   /// `elapsed` is seconds since the quest was accepted, `stored` the progress
   /// Discord has.
   pub fn new(raw_target: f64, quicker: bool, elapsed: f64, stored: f64) -> Self {
      let finish_at = if quicker {
         (raw_target - VIDEO_LEEWAY).max(0.0)
      } else {
         raw_target
      };
      let start = if quicker {
         elapsed.max(1.0)
      } else {
         stored.max(0.0)
      };
      let shown = start.min(finish_at);
      let reported = start.min(raw_target);
      let left = (finish_at - shown).max(0.0);
      let cover = (raw_target - reported).max(0.0);
      Self {
         report_target: raw_target,
         finish_at,
         shown,
         reported,
         speed: if left > 0.0 { cover / left } else { 0.0 },
         next_report: 0.0,
         started: reported <= 0.0,
      }
   }

   pub fn finished(&self) -> bool {
      self.shown >= self.finish_at
   }

   /// The first report, when the quest already has progress to claim.
   pub fn opening(&mut self, rng: &mut Rng) -> Option<f64> {
      if self.started {
         return None;
      }
      self.started = true;
      let first = self.reported.min(self.report_target);
      self.next_report = first + rng.between(6.0, 8.0);
      Some(first)
   }

   /// Moves on by `seconds` and gives the timestamp to report now, if one is
   /// due.
   pub fn tick(&mut self, seconds: f64, rng: &mut Rng) -> Option<f64> {
      self.shown = (self.shown + seconds).min(self.finish_at);
      self.reported = (self.reported + seconds * self.speed).min(self.report_target);
      if !self.started || self.reported < self.next_report || self.finished() {
         return None;
      }
      let spare = (self.reported - self.next_report).max(0.0);
      let report = (self.next_report + rng.between(0.0, spare)).min(self.report_target);
      self.next_report = report + rng.between(6.0, 8.0);
      Some(report)
   }

   /// The last report, which finishes the quest once the run is done.
   pub fn closing(&self) -> f64 {
      if self.finished() {
         self.report_target
      } else {
         self.reported.min(self.report_target)
      }
   }
}

/// Wait before the next play heartbeat: until the target plus a second, at most
/// a minute.
pub fn heartbeat_wait_ms(progress: f64, target: f64) -> u64 {
   let left = ((target - progress).max(0.0) * 1000.0).round();
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped to a minute"
   )]
   let left = left.min(MAX_HEARTBEAT_MS as f64) as u64;
   if left < MAX_HEARTBEAT_MS {
      left + 1000
   } else {
      MAX_HEARTBEAT_MS
   }
}

/// Milliseconds since 1970 for Discord's `2026-12-11T03:04:05.123000+00:00`
/// timestamps.
pub fn parse_time(text: &str) -> Option<u64> {
   let bytes = text.as_bytes();
   let num = |from: usize, len: usize| -> Option<i64> {
      let part = text.get(from..from + len)?;
      part
         .bytes()
         .all(|b| b.is_ascii_digit())
         .then(|| part.parse().ok())?
   };
   if bytes.len() < 19 || bytes[4] != b'-' || bytes[10] != b'T' {
      return None;
   }
   let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
   let (hour, minute, second) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
   let mut rest = &text[19..];
   let mut millis = 0i64;
   if let Some(frac) = rest.strip_prefix('.') {
      let digits = frac.bytes().take_while(u8::is_ascii_digit).count();
      let first3 = &frac[..digits.min(3)];
      millis =
         first3.parse::<i64>().unwrap_or(0) * 10i64.pow(3 - u32::try_from(first3.len()).ok()?);
      rest = &frac[digits..];
   }
   let offset = match rest {
      "" | "Z" => 0,
      tz if tz.len() == 6 => {
         let sign = if tz.starts_with('-') { -1 } else { 1 };
         sign * (tz[1..3].parse::<i64>().ok()? * 60 + tz[4..6].parse::<i64>().ok()?)
      },
      _ => return None,
   };
   // Days from civil, Howard Hinnant's method.
   let y = if month <= 2 { year - 1 } else { year };
   let era = y.div_euclid(400);
   let yoe = y - era * 400;
   let mp = (month + 9) % 12;
   let doy = (153 * mp + 2) / 5 + day - 1;
   let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
   let days = era * 146_097 + doe - 719_468;
   let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - offset * 60;
   u64::try_from(seconds * 1000 + millis).ok()
}

/// The sound an alert plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
   /// Two soft rising notes.
   Chime,
   /// One short bright blip.
   Bop,
   /// Three quick notes going up.
   Fanfare,
}

const RATE: u32 = 22_050;

/// A short 16-bit mono WAV for `tone`.
pub fn wav(tone: Tone) -> Vec<u8> {
   let notes: &[(f64, f64)] = match tone {
      Tone::Chime => &[(659.25, 0.16), (987.77, 0.32)],
      Tone::Bop => &[(880.0, 0.12)],
      Tone::Fanfare => &[(523.25, 0.1), (659.25, 0.1), (783.99, 0.28)],
   };
   let mut samples = Vec::new();
   for &(freq, length) in notes {
      #[expect(
         clippy::cast_possible_truncation,
         clippy::cast_sign_loss,
         reason = "under a second of samples"
      )]
      let count = (f64::from(RATE) * length) as usize;
      for i in 0..count {
         #[expect(clippy::cast_precision_loss, reason = "small sample counts")]
         let (t, done) = (i as f64 / f64::from(RATE), i as f64 / count as f64);
         let attack = (t / 0.008).min(1.0);
         let fade = (1.0 - done).powi(2);
         let wave = (std::f64::consts::TAU * freq * t).sin()
            + 0.25 * (std::f64::consts::TAU * freq * 2.0 * t).sin();
         #[expect(clippy::cast_possible_truncation, reason = "kept inside i16")]
         samples.push((wave * attack * fade * 0.45 * f64::from(i16::MAX)) as i16);
      }
   }
   let data = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX);
   let mut out = Vec::with_capacity(44 + samples.len() * 2);
   out.extend_from_slice(b"RIFF");
   out.extend_from_slice(&(36 + data).to_le_bytes());
   out.extend_from_slice(b"WAVEfmt ");
   out.extend_from_slice(&16u32.to_le_bytes());
   out.extend_from_slice(&1u16.to_le_bytes());
   out.extend_from_slice(&1u16.to_le_bytes());
   out.extend_from_slice(&RATE.to_le_bytes());
   out.extend_from_slice(&(RATE * 2).to_le_bytes());
   out.extend_from_slice(&2u16.to_le_bytes());
   out.extend_from_slice(&16u16.to_le_bytes());
   out.extend_from_slice(b"data");
   out.extend_from_slice(&data.to_le_bytes());
   for sample in samples {
      out.extend_from_slice(&sample.to_le_bytes());
   }
   out
}

/// The quest id in `/quests/{id}/enroll`.
pub fn quest_in_path(path: &str) -> Option<u64> {
   path
      .strip_prefix("/quests/")?
      .split('/')
      .next()?
      .parse()
      .ok()
}

/// Ids kept in storage as a comma list.
pub fn id_list(text: &str) -> Vec<u64> {
   text
      .split(',')
      .filter_map(|id| id.trim().parse().ok())
      .collect()
}

pub fn id_text(ids: &[u64]) -> String {
   ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",")
}

/// The number the server-list button shows: quests running now, else quests
/// still waiting to be finished. Empty draws the icon alone.
#[must_use]
pub fn button_label(running: usize, waiting: usize) -> String {
   if running > 0 {
      running.to_string()
   } else if waiting > 0 {
      waiting.to_string()
   } else {
      String::new()
   }
}

/// Quests a press on the server-list button should start, as (id, already
/// accepted): completable ones only, each once, in list order.
#[must_use]
pub fn manual_starts(quests: &[(u64, bool, bool)]) -> Vec<(u64, bool)> {
   let mut starts = Vec::new();
   for &(id, enrolled, completable) in quests {
      if completable && !starts.iter().any(|&(have, _)| have == id) {
         starts.push((id, enrolled));
      }
   }
   starts
}

/// What the toast after a press on the server-list button says.
#[must_use]
pub fn manual_summary(started: usize, accepted: usize) -> String {
   if started == 0 {
      return "Quest Completer: no quests to finish right now".to_owned();
   }
   let noun = if started == 1 { "quest" } else { "quests" };
   if accepted > 0 {
      format!("Quest Completer: finishing {started} {noun}, {accepted} just accepted")
   } else {
      format!("Quest Completer: finishing {started} {noun}")
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn picks_video_first_and_skips_disabled() {
      let present = ["PLAY_ON_DESKTOP", "WATCH_VIDEO"];
      assert_eq!(pick(&present, |_| true), Some("WATCH_VIDEO"));
      assert_eq!(
         pick(&present, |ty| ty != "WATCH_VIDEO"),
         Some("PLAY_ON_DESKTOP")
      );
      assert_eq!(
         pick(&["ACHIEVEMENT_IN_ACTIVITY"], |_| true),
         Some("ACHIEVEMENT_IN_ACTIVITY")
      );
      assert_eq!(pick(&["STREAM_ON_DESKTOP"], |_| true), None);
      assert_eq!(kind("PLAY_ACTIVITY"), Some(Kind::Play));
      assert_eq!(kind("ACHIEVEMENT_IN_ACTIVITY"), Some(Kind::Play));
   }

   #[test]
   fn ignored_ids_are_read_from_free_text() {
      assert!(skipped("1, 2 3\n4", 3));
      assert!(skipped("1412491570820812933", 1_412_491_570_820_812_933));
      assert!(!skipped("1,2", 3));
      assert!(!skipped("", 1));
      assert_eq!(listed_ids("1, x, 2"), vec![1, 2]);
   }

   #[test]
   fn only_quests_with_something_left_are_remembered() {
      assert_eq!(
         worrying([(1, false), (2, true), (3, false)]),
         vec![1, 3]
      );
      assert!(worrying([]).is_empty());
      assert_eq!(watch_ids(&watch_text(99, &[4, 5])), (99, vec![4, 5]));
      assert_eq!(watch_ids("junk"), (0, Vec::new()));
   }

   #[test]
   fn a_running_quest_missing_from_the_list_is_named() {
      assert_eq!(missing_ids(&[7, 8, 9], &[8]), vec![7, 9]);
      assert!(missing_ids(&[7], &[7]).is_empty());
      assert!(missing_ids(&[], &[7]).is_empty());
   }

   #[test]
   fn an_empty_list_after_a_full_one_warns_once() {
      let full = watch_text(1_000, &[1, 2]);

      // Still full: no warning, and the memory moves on.
      let (warn, stored) = hidden_warning(&full, 2_000, 2, &[1, 2]);
      assert!(!warn);

      // Now empty while the remembered quests are recent: one warning.
      let (warn, stored) = hidden_warning(&stored, 3_000, 0, &[]);
      assert!(warn);

      // And not again for the same run.
      let (warn, _) = hidden_warning(&stored, 4_000, 0, &[]);
      assert!(!warn);

      // A day-old memory is stale.
      let old = watch_text(0, &[1, 2]);
      let (warn, _) = hidden_warning(&old, WATCH_MS + 1, 0, &[]);
      assert!(!warn);

      // Nothing was worth finishing, so nothing is remembered to warn about.
      let (_, done) = hidden_warning(&full, 5_000, 2, &[]);
      let (warn, _) = hidden_warning(&done, 6_000, 0, &[]);
      assert!(!warn);
   }

   #[test]
   fn claims_a_finished_reward_once() {
      assert!(should_claim(true, true, false, false));
      assert!(!should_claim(false, true, false, false));
      assert!(!should_claim(true, false, false, false));
      assert!(!should_claim(true, true, true, false));
      assert!(!should_claim(true, true, false, true));
   }

   #[test]
   fn a_muted_notice_is_quiet() {
      assert!(notice(false, true));
      assert!(!notice(true, true));
      assert!(!notice(false, false));
   }

   #[test]
   fn waits_out_a_rate_limit() {
      assert_eq!(retry_wait_ms(500, 1, None), 2_500);
      assert_eq!(retry_wait_ms(429, 1, Some(2.0)), 2_250);
      assert_eq!(retry_wait_ms(429, 1, None), 30_250);
      assert_eq!(retry_wait_ms(429, 1, Some(9_999.0)), 600_250);
      assert_eq!(retry_wait_ms(429, 3, Some(2.0)), 0);
      assert_eq!(retry_wait_ms(500, 3, None), 0);
   }

   #[test]
   fn quicker_video_finishes_24_seconds_early_and_reports_the_full_target() {
      let mut rng = Rng::new(7);
      let mut video = Video::new(900.0, true, 0.0, 0.0);
      assert!((video.finish_at - 876.0).abs() < 1.0e-9);
      assert_eq!(video.opening(&mut rng), Some(1.0));
      let mut reports = Vec::new();
      let mut seconds = 0;
      while !video.finished() {
         reports.extend(video.tick(1.0, &mut rng));
         seconds += 1;
      }
      assert_eq!(seconds, 875);
      assert!((video.closing() - 900.0).abs() < 1.0e-9);
      for pair in reports.windows(2) {
         let gap = pair[1] - pair[0];
         assert!(gap >= 6.0 && gap < 16.0, "gap {gap}");
      }
      assert!(reports.iter().all(|&r| r <= 900.0));
   }

   #[test]
   fn time_already_passed_counts_when_quicker() {
      let video = Video::new(900.0, true, 1000.0, 0.0);
      assert!(video.finished());
      assert!((video.closing() - 900.0).abs() < 1.0e-9);
      let slow = Video::new(900.0, false, 1000.0, 120.0);
      assert!((slow.shown - 120.0).abs() < 1.0e-9);
   }

   #[test]
   fn heartbeat_waits() {
      assert_eq!(heartbeat_wait_ms(0.0, 900.0), 60_000);
      assert_eq!(heartbeat_wait_ms(890.0, 900.0), 11_000);
      assert_eq!(heartbeat_wait_ms(900.0, 900.0), 1000);
   }

   #[test]
   fn parses_discord_times() {
      assert_eq!(parse_time("1970-01-01T00:00:01.5+00:00"), Some(1500));
      assert_eq!(
         parse_time("2026-12-11T03:04:05.123000+00:00"),
         Some(1_796_958_245_123)
      );
      assert_eq!(
         parse_time("2026-12-11T13:04:05+10:00"),
         Some(1_796_958_245_000)
      );
      assert_eq!(parse_time("nope"), None);
   }

   #[test]
   fn wav_header_is_sound() {
      let bytes = wav(Tone::Chime);
      assert_eq!(&bytes[..4], b"RIFF");
      assert_eq!(&bytes[8..16], b"WAVEfmt ");
      let data = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
      assert_eq!(bytes.len(), 44 + data);
      assert!(bytes.len() < 4 * 1024 * 1024);
   }

   #[test]
   fn ids() {
      assert_eq!(
         quest_in_path("/quests/1412491570820812933/enroll"),
         Some(1_412_491_570_820_812_933)
      );
      assert_eq!(id_list("1, 2,x,3"), vec![1, 2, 3]);
      assert_eq!(id_text(&[1, 2]), "1,2");
   }

   #[test]
   fn button_shows_running_then_waiting() {
      assert_eq!(button_label(0, 0), "");
      assert_eq!(button_label(0, 3), "3");
      assert_eq!(button_label(2, 3), "2");
   }

   #[test]
   fn a_press_starts_completable_quests_once() {
      let starts =
         manual_starts(&[(1, true, true), (2, false, true), (3, true, false), (2, false, true)]);
      assert_eq!(starts, vec![(1, true), (2, false)]);
      assert!(manual_starts(&[]).is_empty());
   }

   #[test]
   fn a_press_summary_counts() {
      assert_eq!(manual_summary(0, 0), "Quest Completer: no quests to finish right now");
      assert_eq!(manual_summary(1, 0), "Quest Completer: finishing 1 quest");
      assert_eq!(manual_summary(3, 1), "Quest Completer: finishing 3 quests, 1 just accepted");
   }
}
