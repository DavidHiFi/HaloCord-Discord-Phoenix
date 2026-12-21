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
pub const TASK_ORDER: [&str; 8] = [
   "WATCH_VIDEO",
   "WATCH_VIDEO_ON_MOBILE",
   "PLAY_ON_DESKTOP",
   "PLAY_ON_DESKTOP_V2",
   "PLAY_ON_XBOX",
   "PLAY_ON_PLAYSTATION",
   "PLAY_ACTIVITY",
   "ACHIEVEMENT_IN_ACTIVITY",
];

pub fn kind(task: &str) -> Option<Kind> {
   match task {
      "WATCH_VIDEO" | "WATCH_VIDEO_ON_MOBILE" => Some(Kind::Watch),
      "PLAY_ON_DESKTOP"
      | "PLAY_ON_DESKTOP_V2"
      | "PLAY_ON_XBOX"
      | "PLAY_ON_PLAYSTATION"
      | "PLAY_ACTIVITY"
      | "ACHIEVEMENT_IN_ACTIVITY" => Some(Kind::Play),
      _ => None,
   }
}

/// Retry delays in milliseconds when Phoenix has not finished signing in yet.
#[must_use]
pub fn session_retry_delay(attempt: usize) -> Option<u32> {
   [1_000, 3_000, 5_000, 10_000].get(attempt).copied()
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
   // Any other refusal (403 for a quest this account can't run, 404, ...)
   // answers the same way every time, so it is not tried again.
   if (400..500).contains(&status) {
      return 0;
   }
   2_500
}

/// How long to wait before asking for the quest list again after a 429:
/// Discord's `retry_after`, held to a minute so a check never stalls long.
/// `None` once three tries are used up.
#[must_use]
pub fn list_retry_ms(attempt: u32, retry_after: Option<f64>) -> Option<u32> {
   if attempt >= 3 {
      return None;
   }
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped to 1..=60 seconds"
   )]
   let ms = (retry_after.unwrap_or(5.0).clamp(1.0, 60.0) * 1000.0) as u32;
   Some(ms + 250)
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

/// How often a watched video moves on, as the original's 250 ms timer did.
pub const VIDEO_TICK_MS: u32 = 250;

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

/// The original's indicator on the quest button: the count of quests worth a
/// look as the label, and the pill as the button lit up. Gives the label and
/// whether to light it.
#[must_use]
pub fn indicator(badge: bool, pill: bool, count: usize) -> (String, bool) {
   let label = if badge && count > 0 {
      count.to_string()
   } else {
      String::new()
   };
   (label, pill && count > 0)
}

/// Reward types as Discord numbers them, with the original's option names.
/// Type 0 represents unrecognized or missing reward types.
pub const REWARD_TYPES: [(u8, &str, &str); 6] = [
   (4, "orbs", "Orbs"),
   (5, "nitro", "Nitro Codes"),
   (1, "reward-codes", "Reward Codes"),
   (2, "in-game", "In Game Items"),
   (3, "collectibles", "Profile Collectibles"),
   (0, "other", "Other Rewards"),
];

/// Task types with the original's option names.
pub const TASK_TYPES: [(&str, &str); 10] = [
   ("WATCH_VIDEO", "Watch Video"),
   ("WATCH_VIDEO_ON_MOBILE", "Watch Video on Mobile"),
   ("ACHIEVEMENT_IN_ACTIVITY", "Achievement in Activity"),
   ("ACHIEVEMENT_IN_GAME", "Achievement in Game"),
   ("PLAY_ACTIVITY", "Play Activity"),
   ("PLAY_ON_DESKTOP", "Play on Desktop"),
   ("PLAY_ON_DESKTOP_V2", "Play on Desktop V2"),
   ("STREAM_ON_DESKTOP", "Stream on Desktop"),
   ("PLAY_ON_PLAYSTATION", "Play on PlayStation"),
   ("PLAY_ON_XBOX", "Play on Xbox"),
];

/// Every type counted, the original's default.
pub const ALL_TYPES: &str = "orbs, nitro, reward-codes, in-game, collectibles, other, WATCH_VIDEO, \
                             WATCH_VIDEO_ON_MOBILE, ACHIEVEMENT_IN_ACTIVITY, \
                             ACHIEVEMENT_IN_GAME, PLAY_ACTIVITY, PLAY_ON_DESKTOP, \
                             PLAY_ON_DESKTOP_V2, STREAM_ON_DESKTOP, PLAY_ON_PLAYSTATION, \
                             PLAY_ON_XBOX";

/// Whether the comma-separated `text` names `key`.
#[must_use]
pub fn type_on(text: &str, key: &str) -> bool {
   text
      .split(',')
      .any(|word| word.trim().eq_ignore_ascii_case(key))
}

/// `text` with `key` added or taken out.
#[must_use]
pub fn set_type(text: &str, key: &str, on: bool) -> String {
   let mut words: Vec<&str> = text
      .split(',')
      .map(str::trim)
      .filter(|word| !word.is_empty() && !word.eq_ignore_ascii_case(key))
      .collect();
   if on {
      words.push(key);
   }
   words.join(", ")
}

/// The original's included-type match: one of the quest's rewards and one of
/// its tasks must both be counted. Unknown or empty reward lists match "other".
#[must_use]
pub fn included(text: &str, rewards: &[u8], tasks: &[&str]) -> bool {
   let reward = if rewards.is_empty() {
      type_on(text, "other")
   } else {
      rewards.iter().any(|kind| {
         let key = REWARD_TYPES
            .iter()
            .find(|(number, ..)| number == kind)
            .map_or("other", |(_, key, _)| *key);
         type_on(text, key)
      })
   };
   reward && tasks.iter().any(|task| type_on(text, task))
}

/// The quest name as the original's notices print it: upper case, without a
/// trailing "QUEST".
#[must_use]
pub fn normalize_name(name: &str) -> String {
   let upper = name.trim().to_uppercase();
   upper
      .strip_suffix("QUEST")
      .map_or(upper.clone(), |rest| rest.trim().to_owned())
}

/// The original's new-quest banner, for `count` quests, the first named
/// `name` with id `id`.
#[must_use]
pub fn new_quest_text(count: usize, name: &str, id: u64, excluded: bool) -> (String, String) {
   let name = normalize_name(name);
   match (count, excluded) {
      (1, false) => (
         "New Quest Detected!".to_owned(),
         format!("The {name} Quest is now available."),
      ),
      (1, true) => (
         "New Excluded Quest Detected!".to_owned(),
         format!("The excluded {name} Quest was detected. ID: {id}"),
      ),
      (count, false) => (
         "New Quests Detected!".to_owned(),
         format!("{count} new Quests are now available."),
      ),
      (count, true) => (
         "New Excluded Quests Detected!".to_owned(),
         format!("{count} new excluded Quests were detected. Check the log for their Quest IDs."),
      ),
   }
}

/// The original's completion banner.
#[must_use]
pub fn done_text(name: &str) -> (String, String) {
   (
      "Quest Completed!".to_owned(),
      format!("The {} Quest has completed.", normalize_name(name)),
   )
}

/// The original's toast when accepting a quest fails.
#[must_use]
pub fn enroll_failed_text(name: &str, rate_limited: bool) -> String {
   let why = if rate_limited { " due to rate limits" } else { "" };
   format!("Enrollment in {} Quest failed{why}.", normalize_name(name))
}

/// How long a rate limit blocks accepting, from Discord's `retry_after` in
/// seconds: at least a second, at most ten minutes.
#[must_use]
pub fn rate_limit_ms(retry_after: Option<f64>) -> u64 {
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped to 1..=600 seconds"
   )]
   let ms = (retry_after.unwrap_or(60.0).clamp(1.0, 600.0) * 1000.0) as u64;
   ms
}

/// Seconds between quest checks, held to the original's half hour to twelve
/// hours.
#[must_use]
pub fn fetch_seconds(setting: f64) -> u32 {
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped to 1800..=43200"
   )]
   let seconds = setting.clamp(1800.0, 43_200.0) as u32;
   seconds
}

/// How long an interrupted run stays worth resuming, as in the original.
pub const RESUME_MS: u64 = 60 * 60 * 1000;

/// Whether quests left running at `saved_ms` should be picked up at `now_ms`.
/// Nothing saved, or a save from before this rule, counts as too old.
#[must_use]
pub fn resume_fresh(saved_ms: Option<u64>, now_ms: u64) -> bool {
   saved_ms.is_some_and(|saved| now_ms.saturating_sub(saved) <= RESUME_MS)
}

/// The original's mm:ss, or "Xm Ys" / "Ys" when `spoken`.
#[must_use]
pub fn quest_time(seconds: f64, spoken: bool) -> String {
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "floored and at least 0"
   )]
   let whole = seconds.max(0.0).floor() as u64;
   let (minutes, rest) = (whole / 60, whole % 60);
   if spoken {
      if whole >= 60 {
         format!("{minutes}m {rest}s")
      } else {
         format!("{rest}s")
      }
   } else {
      format!("{minutes:02}:{rest:02}")
   }
}

/// Where one quest stands, as the original's tile button reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
   Running,
   Queued(usize),
   Resuming,
   Accepted,
   NotAccepted,
}

/// The original's tile button text. `progress` and `target` are in seconds,
/// `target` already shortened for quicker videos. Achievement quests finish
/// at once.
#[must_use]
pub fn stage_label(stage: Stage, progress: f64, target: f64, achievement: bool, spoken: bool) -> String {
   let progress = progress.clamp(0.0, target.max(0.0));
   let left = (target - progress).max(0.0);
   let immediate = achievement || left <= 1.0;
   match stage {
      Stage::Running if immediate => "Completing...".to_owned(),
      Stage::Running if spoken => format!("Completing in {}", quest_time(left, true)),
      Stage::Running => format!("Completing ({})", quest_time(left, false)),
      Stage::Queued(at) => format!("Queued ({at})"),
      Stage::Resuming => "Resuming...".to_owned(),
      Stage::Accepted if immediate => "Complete Now".to_owned(),
      Stage::Accepted => {
         let verb = if progress >= 1.0 { "Resume" } else { "Complete" };
         format!("{verb} ({})", quest_time(left, false))
      },
      Stage::NotAccepted if immediate => "Complete Now".to_owned(),
      Stage::NotAccepted => format!("Complete ({})", quest_time(target, false)),
   }
}

/// The original's panel line under a quest: its status and its reward.
#[must_use]
pub fn reward_line(status: &str, orbs: Option<u64>, reward: Option<&str>) -> String {
   match (orbs.filter(|&orbs| orbs > 0), reward.filter(|name| !name.is_empty())) {
      (Some(orbs), _) => format!("{status} for {orbs} Orbs."),
      (None, Some(name)) => format!("{status} for {name}."),
      (None, None) => format!("{status} for an unrecognized reward."),
   }
}

/// The original's per-quest choice: whether to accept a quest and whether to
/// finish it. `manual` is a press on the quest's own button.
#[derive(Clone, Copy, Debug, Default)]
pub struct Process {
   pub manual:         bool,
   pub enrolled:       bool,
   pub finishable:     bool,
   pub counted:        bool,
   pub ignored:        bool,
   pub running:        bool,
   pub stopped:        bool,
   pub all_accepted:   bool,
   pub pause_complete: bool,
   pub auto_enroll:    bool,
   pub pause_enroll:   bool,
}

/// Gives (accept, finish) as the original's `getQuestProcessingAction` does.
#[must_use]
pub fn process(quest: Process) -> (bool, bool) {
   if !quest.finishable || (!quest.manual && (!quest.counted || quest.ignored)) {
      return (false, false);
   }
   let finish = (quest.manual || (quest.all_accepted && !quest.pause_complete))
      && !quest.running
      && (quest.manual || !quest.stopped);
   let accept = !quest.enrolled
      && (finish || (!quest.manual && quest.auto_enroll && !quest.pause_enroll));
   (accept, finish)
}

/// Accepting stops for this round after this many failures that were not
/// rate limits.
pub const MAX_ENROLL_FAILURES: usize = 3;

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
      assert_eq!(pick(&["PLAY_ON_DESKTOP_V2"], |_| true), Some("PLAY_ON_DESKTOP_V2"));
      assert_eq!(kind("PLAY_ON_DESKTOP_V2"), Some(Kind::Play));
      assert_eq!(kind("PLAY_ACTIVITY"), Some(Kind::Play));
      assert_eq!(kind("ACHIEVEMENT_IN_ACTIVITY"), Some(Kind::Play));
      assert_eq!(session_retry_delay(0), Some(1_000));
      assert_eq!(session_retry_delay(3), Some(10_000));
      assert_eq!(session_retry_delay(4), None);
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
   fn a_refused_step_is_not_tried_again() {
      assert_eq!(retry_wait_ms(403, 1, None), 0);
      assert_eq!(retry_wait_ms(404, 2, None), 0);
      assert_eq!(retry_wait_ms(502, 1, None), 2_500);
   }

   #[test]
   fn a_limited_quest_list_is_asked_for_again() {
      assert_eq!(list_retry_ms(0, Some(1.5)), Some(1_750));
      assert_eq!(list_retry_ms(1, None), Some(5_250));
      assert_eq!(list_retry_ms(2, Some(999.0)), Some(60_250));
      assert_eq!(list_retry_ms(3, Some(1.0)), None);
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
   fn quarter_second_ticks_finish_on_time_and_report_as_seldom() {
      let mut rng = Rng::new(7);
      let mut video = Video::new(900.0, true, 0.0, 0.0);
      assert_eq!(video.opening(&mut rng), Some(1.0));
      let step = f64::from(VIDEO_TICK_MS) / 1000.0;
      let mut reports = Vec::new();
      let mut ticks = 0;
      while !video.finished() {
         reports.extend(video.tick(step, &mut rng));
         ticks += 1;
      }
      assert_eq!(ticks, 875 * 4);
      for pair in reports.windows(2) {
         let gap = pair[1] - pair[0];
         assert!(gap >= 6.0 && gap < 16.0, "gap {gap}");
      }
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

   #[test]
   fn indicator_follows_mode_and_count() {
      assert_eq!(indicator(true, true, 0), (String::new(), false));
      assert_eq!(indicator(true, true, 3), ("3".to_owned(), true));
      assert_eq!(indicator(true, false, 2), ("2".to_owned(), false));
      assert_eq!(indicator(false, true, 2), (String::new(), true));
      assert_eq!(indicator(false, false, 9), (String::new(), false));
   }

   #[test]
   fn included_needs_a_counted_reward_and_task() {
      assert!(included(ALL_TYPES, &[4], &["WATCH_VIDEO"]));
      assert!(included(ALL_TYPES, &[], &["WATCH_VIDEO"]));
      assert!(included(ALL_TYPES, &[9], &["WATCH_VIDEO"]));
      assert!(!included("orbs, WATCH_VIDEO", &[9], &["WATCH_VIDEO"]));
      assert!(!included("orbs", &[4], &["WATCH_VIDEO"]));
      assert!(included("orbs, watch_video", &[4], &["WATCH_VIDEO"]));
      assert!(!included("nitro, WATCH_VIDEO", &[4], &["WATCH_VIDEO"]));
      for (number, key, _) in REWARD_TYPES {
         assert!(type_on(ALL_TYPES, key), "{key} {number}");
      }
      for (task, _) in TASK_TYPES {
         assert!(type_on(ALL_TYPES, task), "{task}");
      }
   }

   #[test]
   fn set_type_adds_and_removes_once() {
      assert_eq!(set_type("orbs, nitro", "nitro", false), "orbs");
      assert_eq!(set_type("orbs", "nitro", true), "orbs, nitro");
      assert_eq!(set_type("orbs, NITRO", "nitro", true), "orbs, nitro");
      assert_eq!(set_type("", "orbs", true), "orbs");
   }

   #[test]
   fn notices_read_like_the_original() {
      assert_eq!(normalize_name(" Marvel Rivals Quest "), "MARVEL RIVALS");
      assert_eq!(normalize_name("Fortnite"), "FORTNITE");
      assert_eq!(
         new_quest_text(1, "Fortnite Quest", 7, false),
         ("New Quest Detected!".to_owned(), "The FORTNITE Quest is now available.".to_owned())
      );
      assert_eq!(
         new_quest_text(1, "Fortnite", 7, true),
         (
            "New Excluded Quest Detected!".to_owned(),
            "The excluded FORTNITE Quest was detected. ID: 7".to_owned()
         )
      );
      assert_eq!(new_quest_text(3, "x", 7, false).1, "3 new Quests are now available.");
      assert_eq!(new_quest_text(2, "x", 7, true).0, "New Excluded Quests Detected!");
      assert_eq!(
         done_text("Halo Quest"),
         ("Quest Completed!".to_owned(), "The HALO Quest has completed.".to_owned())
      );
      assert_eq!(enroll_failed_text("Halo", true), "Enrollment in HALO Quest failed due to rate limits.");
      assert_eq!(enroll_failed_text("Halo", false), "Enrollment in HALO Quest failed.");
   }

   #[test]
   fn limits_and_fetch_clamp() {
      assert_eq!(rate_limit_ms(Some(0.2)), 1000);
      assert_eq!(rate_limit_ms(Some(12.5)), 12_500);
      assert_eq!(rate_limit_ms(Some(9999.0)), 600_000);
      assert_eq!(rate_limit_ms(None), 60_000);
      assert_eq!(fetch_seconds(60.0), 1800);
      assert_eq!(fetch_seconds(2700.0), 2700);
      assert_eq!(fetch_seconds(1e9), 43_200);
   }

   #[test]
   fn resume_lasts_an_hour() {
      assert!(!resume_fresh(None, 10));
      assert!(resume_fresh(Some(1_000), 1_000 + RESUME_MS));
      assert!(!resume_fresh(Some(1_000), 1_001 + RESUME_MS));
      assert!(resume_fresh(Some(5_000), 4_000));
   }

   #[test]
   fn times_and_stage_labels() {
      assert_eq!(quest_time(0.0, false), "00:00");
      assert_eq!(quest_time(65.9, false), "01:05");
      assert_eq!(quest_time(900.0, false), "15:00");
      assert_eq!(quest_time(65.0, true), "1m 5s");
      assert_eq!(quest_time(59.0, true), "59s");
      assert_eq!(quest_time(-3.0, true), "0s");
      assert_eq!(stage_label(Stage::Running, 30.0, 90.0, false, false), "Completing (01:00)");
      assert_eq!(stage_label(Stage::Running, 30.0, 90.0, false, true), "Completing in 1m 0s");
      assert_eq!(stage_label(Stage::Running, 89.5, 90.0, false, false), "Completing...");
      assert_eq!(stage_label(Stage::Running, 0.0, 90.0, true, false), "Completing...");
      assert_eq!(stage_label(Stage::Queued(2), 0.0, 90.0, false, false), "Queued (2)");
      assert_eq!(stage_label(Stage::Resuming, 0.0, 90.0, false, false), "Resuming...");
      assert_eq!(stage_label(Stage::Accepted, 0.5, 90.0, false, false), "Complete (01:29)");
      assert_eq!(stage_label(Stage::Accepted, 30.0, 90.0, false, false), "Resume (01:00)");
      assert_eq!(stage_label(Stage::Accepted, 0.0, 0.5, false, false), "Complete Now");
      assert_eq!(stage_label(Stage::NotAccepted, 0.0, 900.0, false, false), "Complete (15:00)");
      assert_eq!(
         reward_line("Completing in 5s", Some(700), Some("a Decoration")),
         "Completing in 5s for 700 Orbs."
      );
      assert_eq!(reward_line("Completed", Some(0), Some("a Decoration")), "Completed for a Decoration.");
      assert_eq!(reward_line("Completed", None, None), "Completed for an unrecognized reward.");
   }

   #[test]
   fn process_matches_the_original() {
      let auto = Process {
         finishable: true,
         counted: true,
         ..Process::default()
      };
      assert_eq!(process(auto), (false, false));
      assert_eq!(process(Process { auto_enroll: true, ..auto }), (true, false));
      assert_eq!(process(Process { auto_enroll: true, pause_enroll: true, ..auto }), (false, false));
      assert_eq!(process(Process { all_accepted: true, ..auto }), (true, true));
      assert_eq!(process(Process { all_accepted: true, enrolled: true, ..auto }), (false, true));
      assert_eq!(process(Process { all_accepted: true, pause_complete: true, enrolled: true, ..auto }), (false, false));
      assert_eq!(process(Process { all_accepted: true, stopped: true, enrolled: true, ..auto }), (false, false));
      assert_eq!(process(Process { all_accepted: true, running: true, enrolled: true, ..auto }), (false, false));
      assert_eq!(process(Process { all_accepted: true, ignored: true, ..auto }), (false, false));
      assert_eq!(process(Process { auto_enroll: true, counted: false, ..auto }), (false, false));
      assert_eq!(process(Process { finishable: false, all_accepted: true, ..auto }), (false, false));
      let manual = Process {
         manual: true,
         finishable: true,
         stopped: true,
         ignored: true,
         pause_complete: true,
         ..Process::default()
      };
      assert_eq!(process(manual), (true, true));
      assert_eq!(process(Process { enrolled: true, ..manual }), (false, true));
      assert_eq!(process(Process { running: true, enrolled: true, ..manual }), (false, false));
   }
}
