use std::{collections::BTreeSet, time::Duration};

pub const PAGE_SIZE: usize = 4;

pub fn page_bounds(selected: usize, count: usize) -> (usize, usize) {
   let pages = count.div_ceil(PAGE_SIZE);
   (selected.min(pages.saturating_sub(1)), pages)
}

#[test]
fn paging_keeps_the_last_quest_reachable_when_filters_change() {
   assert_eq!(page_bounds(0, 0), (0, 0));
   assert_eq!(page_bounds(0, 4), (0, 1));
   assert_eq!(page_bounds(1, 5), (1, 2));
   assert_eq!(page_bounds(1, 4), (0, 1));
   assert_eq!(page_bounds(usize::MAX, 101), (25, 26));
}

/// The server rail renders up to four digits as a badge over the icon.
pub fn rail_count(count: usize, indicator: &str) -> String {
   if count > 0 && matches!(indicator, "both" | "badge") {
      count.min(9999).to_string()
   } else {
      String::new()
   }
}

#[test]
fn rail_badge_never_wraps_under_the_icon() {
   assert_eq!(rail_count(12, "both"), "12");
   assert_eq!(rail_count(99999, "badge"), "9999");
   assert_eq!(rail_count(1, "pill"), "");
   assert_eq!(rail_count(0, "both"), "");
}

pub const COUNTED_TYPES: &str = "orbs, nitro, reward-codes, in-game, collectibles, WATCH_VIDEO, \
   WATCH_VIDEO_ON_MOBILE, ACHIEVEMENT_IN_ACTIVITY, ACHIEVEMENT_IN_GAME, PLAY_ACTIVITY, \
   PLAY_ON_DESKTOP, PLAY_ON_DESKTOP_V2, STREAM_ON_DESKTOP, PLAY_ON_PLAYSTATION, PLAY_ON_XBOX, other";

pub const TYPE_CHOICES: &[(&str, &str)] = &[
   ("orbs", "Orbs"),
   ("nitro", "Nitro"),
   ("reward-codes", "Reward codes"),
   ("in-game", "In-game items"),
   ("collectibles", "Profile collectibles"),
   ("WATCH_VIDEO", "Desktop videos"),
   ("WATCH_VIDEO_ON_MOBILE", "Phone videos"),
   ("PLAY_ON_DESKTOP", "Desktop games"),
   ("PLAY_ON_DESKTOP_V2", "Desktop games with the newer tracker"),
   ("STREAM_ON_DESKTOP", "Game streams"),
   ("PLAY_ON_XBOX", "Xbox games"),
   ("PLAY_ON_PLAYSTATION", "PlayStation games"),
   ("PLAY_ACTIVITY", "Discord Activities"),
   ("ACHIEVEMENT_IN_ACTIVITY", "Activity achievements"),
   ("ACHIEVEMENT_IN_GAME", "Game achievements"),
   ("other", "Other tasks and rewards"),
];

#[must_use]
pub fn count_filter(text: &str) -> BTreeSet<&str> {
   text.split(',').map(str::trim).filter(|item| !item.is_empty()).collect()
}

#[must_use]
pub fn count_type(text: &str, key: &str, on: bool) -> String {
   let mut selected = count_filter(text);
   if on {
      selected.insert(key);
   } else {
      selected.remove(key);
   }
   selected.into_iter().collect::<Vec<_>>().join(", ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
   RewardReady,
   Accepted,
   Available,
   Claimed,
   Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deadline {
   Task(u64),
   Claim(u64),
}

impl Deadline {
   #[must_use]
   pub const fn at(self) -> u64 {
      match self {
         Self::Task(at) | Self::Claim(at) => at,
      }
   }

   #[must_use]
   pub const fn label(self, now: u64) -> &'static str {
      match self {
         Self::Task(at) if now < at => "Task ends",
         Self::Task(_) => "Task ended",
         Self::Claim(at) if now < at => "Claim by",
         Self::Claim(_) => "Claim deadline passed",
      }
   }
}

impl Status {
   #[must_use]
   pub const fn label(self) -> &'static str {
      match self {
         Self::RewardReady => "Ready to claim",
         Self::Accepted => "Accepted",
         Self::Available => "Available to accept",
         Self::Claimed => "Reward claimed",
         Self::Ended => "Ended",
      }
   }

   #[must_use]
   pub const fn waiting(self) -> bool {
      matches!(self, Self::RewardReady | Self::Accepted | Self::Available)
   }

   #[must_use]
   pub const fn ignore_action(self, ignored: bool) -> Option<bool> {
      if ignored {
         Some(false)
      } else if self.waiting() {
         Some(true)
      } else {
         None
      }
   }
}

#[derive(Debug, PartialEq)]
pub struct Quest {
   pub id: u64,
   pub name: String,
   pub expires: Option<u64>,
   pub reward_expires: Option<u64>,
   pub enrolled: bool,
   pub completed: bool,
   pub claimed: bool,
   pub tasks: Vec<Task>,
   pub join: Requirement,
   pub rewards: Vec<String>,
   pub reward_types: Vec<&'static str>,
}

impl Quest {
   #[must_use]
   pub fn status(&self, now: u64) -> Status {
      if self.claimed {
         Status::Claimed
      } else if self.deadline().is_some_and(|deadline| deadline.at() <= now) {
         Status::Ended
      } else if self.completed {
         Status::RewardReady
      } else if self.enrolled {
         Status::Accepted
      } else {
         Status::Available
      }
   }

   #[must_use]
   pub fn deadline(&self) -> Option<Deadline> {
      if self.claimed {
         None
      } else if self.completed {
         self.reward_expires.map(Deadline::Claim)
      } else {
         self.expires.map(Deadline::Task)
      }
   }

   #[must_use]
   pub fn counted(&self, selected: &BTreeSet<&str>) -> bool {
      fn group_matches<'a>(keys: impl IntoIterator<Item = &'a str>, selected: &BTreeSet<&str>) -> bool {
         let mut keys = keys.into_iter().peekable();
         if keys.peek().is_none() {
            return selected.contains("other");
         }
         keys.any(|key| selected.contains(key))
      }
      group_matches(self.reward_types.iter().copied(), selected)
         && group_matches(self.tasks.iter().map(|task| task.kind.key()), selected)
   }
}

#[must_use]
pub fn next_redraw(quests: &[Quest], refresh_after: Option<u64>, now: u64) -> Option<u64> {
   quests.iter().filter_map(Quest::deadline).map(Deadline::at).chain(refresh_after)
      .filter(|&deadline| deadline > now).min()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshControl {
   Ready,
   Refreshing,
   Paused,
}

impl RefreshControl {
   #[must_use]
   pub const fn at(in_flight: bool, refresh_after: u64, now: u64) -> Self {
      if in_flight {
         Self::Refreshing
      } else if now < refresh_after {
         Self::Paused
      } else {
         Self::Ready
      }
   }

   #[must_use]
   pub const fn label(self) -> &'static str {
      match self {
         Self::Ready => "Refresh",
         Self::Refreshing => "Refreshing…",
         Self::Paused => "Refresh paused",
      }
   }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Requirement {
   All,
   Any,
   Unknown,
}

impl Requirement {
   #[must_use]
   pub fn read(operator: Option<&str>) -> Self {
      match operator {
         Some(value) if value.eq_ignore_ascii_case("and") => Self::All,
         Some(value) if value.eq_ignore_ascii_case("or") => Self::Any,
         _ => Self::Unknown,
      }
   }
}

#[derive(Debug, PartialEq)]
pub struct Task {
   pub kind: TaskKind,
   pub applications: Vec<String>,
   pub target: Option<f64>,
   pub reported: Option<f64>,
}

impl Task {
   #[must_use]
   #[expect(clippy::cast_possible_truncation, reason = "the ratio is constrained to 0 through 1")]
   pub fn progress(&self) -> (String, Option<f32>) {
      let target = self.target.and_then(valid_amount).filter(|&target| target > 0.0);
      let reported = self.reported.and_then(valid_amount);
      let format = |n| self.kind.amount(n);
      match (reported, target) {
         (Some(done), Some(goal)) => (
            format!("{} of {}", format(done), format(goal)),
            Some((done / goal).min(1.0) as f32),
         ),
         (None, Some(goal)) => (format!("Target {} · No progress reported", format(goal)), None),
         (Some(done), None) => (format!("{} reported", format(done)), None),
         (None, None) => ("No progress reported".to_owned(), None),
      }
   }
}

#[must_use]
pub fn valid_amount(amount: f64) -> Option<f64> {
   (amount.is_finite() && amount >= 0.0).then_some(amount)
}

#[must_use]
pub fn reported_progress(kind: TaskKind, task_sample: Option<f64>, stream_seconds: Option<f64>) -> Option<f64> {
   match (kind, task_sample) {
      (TaskKind::Stream, None) => stream_seconds.and_then(valid_amount),
      (_, sample) => sample.and_then(valid_amount),
   }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
   Video,
   MobileVideo,
   Desktop,
   DesktopV2,
   Xbox,
   Playstation,
   Stream,
   Activity,
   GameAchievement,
   ActivityAchievement,
   Other,
}

impl TaskKind {
   #[must_use]
   pub fn read(key: &str) -> Self {
      match key {
         "WATCH_VIDEO" => Self::Video,
         "WATCH_VIDEO_ON_MOBILE" => Self::MobileVideo,
         "PLAY_ON_DESKTOP" => Self::Desktop,
         "PLAY_ON_DESKTOP_V2" => Self::DesktopV2,
         "PLAY_ON_XBOX" => Self::Xbox,
         "PLAY_ON_PLAYSTATION" => Self::Playstation,
         "STREAM_ON_DESKTOP" => Self::Stream,
         "PLAY_ACTIVITY" => Self::Activity,
         "ACHIEVEMENT_IN_GAME" => Self::GameAchievement,
         "ACHIEVEMENT_IN_ACTIVITY" => Self::ActivityAchievement,
         _ => Self::Other,
      }
   }

   #[must_use]
   pub const fn key(self) -> &'static str {
      match self {
         Self::Video => "WATCH_VIDEO",
         Self::MobileVideo => "WATCH_VIDEO_ON_MOBILE",
         Self::Desktop => "PLAY_ON_DESKTOP",
         Self::DesktopV2 => "PLAY_ON_DESKTOP_V2",
         Self::Xbox => "PLAY_ON_XBOX",
         Self::Playstation => "PLAY_ON_PLAYSTATION",
         Self::Stream => "STREAM_ON_DESKTOP",
         Self::Activity => "PLAY_ACTIVITY",
         Self::GameAchievement => "ACHIEVEMENT_IN_GAME",
         Self::ActivityAchievement => "ACHIEVEMENT_IN_ACTIVITY",
         Self::Other => "other",
      }
   }

   #[must_use]
   pub const fn label(self) -> &'static str {
      match self {
         Self::Video => "Watch the quest video",
         Self::MobileVideo => "Watch the quest video in Discord on your phone",
         Self::Desktop | Self::DesktopV2 => "Play on your computer",
         Self::Xbox => "Play on Xbox",
         Self::Playstation => "Play on PlayStation",
         Self::Stream => "Stream the game to a friend on Discord",
         Self::Activity => "Play the Discord Activity",
         Self::GameAchievement => "Earn the in-game achievement",
         Self::ActivityAchievement => "Earn the Discord Activity achievement",
         Self::Other => "See the requirements in Discord",
      }
   }

   fn amount(self, amount: f64) -> String {
      if matches!(self, Self::GameAchievement | Self::ActivityAchievement | Self::Other) {
         return format!("{amount}");
      }
      let Ok(duration) = Duration::try_from_secs_f64(amount) else {
         return format!("{amount} sec");
      };
      let seconds = duration.as_secs();
      let millis = duration.subsec_millis();
      let (minutes, seconds) = (seconds / 60, seconds % 60);
      if amount > 0.0 && amount < 0.001 {
         return "Less than 0.001 sec".to_owned();
      }
      if millis > 0 {
         let seconds = format!("{seconds}.{millis:03}");
         let seconds = seconds.trim_end_matches('0');
         return if minutes == 0 { format!("{seconds} sec") } else {
            format!("{minutes} min {seconds} sec")
         };
      }
      match (minutes, seconds) {
         (0, seconds) => format!("{seconds} sec"),
         (minutes, 0) => format!("{minutes} min"),
         (minutes, seconds) => format!("{minutes} min {seconds} sec"),
      }
   }
}

#[must_use]
pub fn ignored_ids(text: &str) -> BTreeSet<u64> {
   text.split(',').filter_map(|value| value.trim().parse().ok()).collect()
}

#[must_use]
pub fn ignored_text(ids: &BTreeSet<u64>) -> String {
   ids.iter().map(u64::to_string).collect::<Vec<_>>().join(", ")
}

#[must_use]
pub fn ignored_key(account: u64) -> String {
   format!("ignoredQuestIDsFor{account}")
}

/// The old setting carries the owner once its previously unscoped IDs have been assigned.
#[must_use]
pub fn bind_legacy_ignored(text: &str, account: u64) -> Option<String> {
   if text.contains(':') {
      return None;
   }
   let ids = ignored_ids(text);
   (!ids.is_empty()).then(|| format!("{account}:{}", ignored_text(&ids)))
}

#[must_use]
pub fn legacy_ignored_for(text: &str, account: u64) -> String {
   if let Some((owner, ids)) = text.split_once(':')
      && owner.parse::<u64>() == Ok(account)
   {
      return ignored_text(&ignored_ids(ids));
   }
   String::new()
}

#[derive(Default)]
pub struct Account {
   pub user: Option<u64>,
   pub next_allowed: u64,
   generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountRequest {
   pub user: u64,
   generation: u64,
}

/// Never reuse a row's event tag when the list is filtered or reordered.
/// A delayed press must not silence a different quest or a different account.
#[derive(Default)]
pub struct RowActions {
   next: u32,
   rows: Vec<(u32, AccountRequest, u64, bool)>,
}

impl RowActions {
   pub fn clear(&mut self) {
      self.rows.clear();
   }

   pub fn add(&mut self, owner: AccountRequest, quest: u64, ignore: bool) -> u32 {
      self.next = self.next.wrapping_add(1).max(1000);
      self.rows.push((self.next, owner, quest, ignore));
      self.next
   }

   pub fn resolve(&self, tag: u32, owner: AccountRequest) -> Option<(u64, bool)> {
      self.rows.iter().find_map(|&(id, account, quest, ignore)| {
         (id == tag && owner == account).then_some((quest, ignore))
      })
   }
}

#[test]
fn ignore_actions_expire_when_reordered_or_signed_out() {
   let mut account = Account::default();
   let mut rows = RowActions::default();
   account.switch(Some(3));
   let owner = account.request().unwrap();
   let old = rows.add(owner, 7, true);
   assert_eq!(rows.resolve(old, owner), Some((7, true)));
   rows.clear();
   let new = rows.add(owner, 9, false);
   assert_eq!(rows.resolve(old, owner), None);
   assert_eq!(rows.resolve(new, owner), Some((9, false)));
   account.switch(None);
   account.switch(Some(3));
   assert_eq!(rows.resolve(new, account.request().unwrap()), None);
}

pub fn short_date(date: &str) -> String {
   let mut parts = date.split('-');
   let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
   if let (Some(year), Some(month), Some(day), None) = (parts.next(), parts.next(), parts.next(), parts.next())
      && let Some(name) = month.parse::<usize>().ok().and_then(|n| months.get(n.checked_sub(1)?))
      && let Ok(day @ 1..=31) = day.parse::<u8>()
   {
      return format!("{day} {name} {year}");
   }
   date.to_owned()
}

#[test]
fn local_date_keeps_the_year_at_new_year() {
   assert_eq!(short_date("2027-01-01"), "1 Jan 2027");
   assert_eq!(short_date("2026-12-31"), "31 Dec 2026");
   assert_eq!(short_date("2027-00-01"), "2027-00-01");
}

impl Account {
   pub fn switch(&mut self, user: Option<u64>) -> bool {
      if self.user == user {
         return false;
      }
      self.user = user;
      self.generation = self.generation.wrapping_add(1);
      self.next_allowed = 0;
      true
   }

   #[must_use]
   pub fn request(&self) -> Option<AccountRequest> {
      Some(AccountRequest { user: self.user?, generation: self.generation })
   }
}

impl AccountRequest {
   #[must_use]
   pub fn matches_owner(self, owner: Option<u64>) -> bool {
      owner == Some(self.user)
   }
}

#[must_use]
pub fn session_retry_delay(attempt: usize) -> Option<u32> {
   [1_000, 3_000, 10_000].get(attempt).copied()
}

#[must_use]
pub fn reward_type(kind: Option<f64>) -> &'static str {
   match kind {
      Some(1.0) => "reward-codes",
      Some(2.0) => "in-game",
      Some(3.0) => "collectibles",
      Some(4.0) => "orbs",
      Some(5.0) => "nitro",
      _ => "other",
   }
}

#[must_use]
pub fn polling_delay(seconds: f64) -> Option<u32> {
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "bounded milliseconds")]
   let delay = (seconds.is_finite() && seconds > 0.0)
      .then(|| (seconds.clamp(1_800.0, 43_200.0) * 1_000.0) as u32);
   delay
}

#[must_use]
pub fn retry_at(now: u64, server_delay: Option<f64>) -> u64 {
   let delay = server_delay
      .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
      .map_or(60.0, |seconds| seconds.max(1.0));
   let millis = Duration::try_from_secs_f64(delay)
      .ok()
      .and_then(|delay| u64::try_from(delay.as_millis()).ok())
      .unwrap_or(u64::MAX);
   now.saturating_add(millis)
}

/// Parses the UTC offset separately because Discord sends both Z and explicit offsets.
#[must_use]
pub fn timestamp_ms(value: &str) -> Option<u64> {
   let (date, time) = value.split_once('T')?;
   let fixed = |text: &str, start, end| {
      let value = text.get(start..end)?;
      if value.bytes().all(|digit| digit.is_ascii_digit()) {
         value.parse::<i64>().ok()
      } else {
         None
      }
   };
   let year = fixed(date, 0, 4)?;
   let month = fixed(date, 5, 7)?;
   let day = fixed(date, 8, 10)?;
   let hour = fixed(time, 0, 2)?;
   let minute = fixed(time, 3, 5)?;
   let second = fixed(time, 6, 8)?;
   if date.len() != 10 || date.get(4..5)? != "-" || date.get(7..8)? != "-"
      || time.get(2..3)? != ":" || time.get(5..6)? != ":"
      || !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..60).contains(&second)
   {
      return None;
   }
   let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
   let months = [31, 28 + i64::from(leap), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
   let before = usize::try_from(month - 1).ok()?;
   if !(1..=*months.get(before)?).contains(&day) {
      return None;
   }
   let days_before = |year: i64| {
      let previous = year - 1;
      365 * previous + previous / 4 - previous / 100 + previous / 400
   };
   let days = days_before(year) - days_before(1970) + months[..before].iter().sum::<i64>() + day - 1;
   let suffix = time.get(8..)?;
   let zone_at = suffix.find(['Z', '+', '-'])?;
   let zone = suffix.get(zone_at..)?;
   let offset = if zone == "Z" {
      0
   } else {
      let hours = fixed(zone, 1, 3)?;
      let minutes = fixed(zone, 4, 6)?;
      if zone.len() != 6 || zone.get(3..4)? != ":"
         || !(0..24).contains(&hours) || !(0..60).contains(&minutes)
      {
         return None;
      }
      let magnitude = hours * 3_600 + minutes * 60;
      if zone.starts_with('-') { -magnitude } else { magnitude }
   };
   let fraction = suffix.get(..zone_at)?;
   let mut millis = 0;
   if !fraction.is_empty() {
      let digits = fraction.strip_prefix('.')?;
      if digits.is_empty() || !digits.bytes().all(|digit| digit.is_ascii_digit()) {
         return None;
      }
      for (digit, place) in digits.bytes().zip([100, 10, 1]) {
         millis += i64::from(digit - b'0') * place;
      }
   }
   let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second - offset;
   u64::try_from(seconds * 1_000 + millis).ok()
}

#[cfg(test)]
mod tests {
   use super::{self as logic, Deadline, Quest, RefreshControl, Requirement, Status, Task, TaskKind};

   fn quest() -> Quest {
      Quest {
         id: 123,
         name: "Sample quest".to_owned(),
         expires: Some(10_000),
         reward_expires: None,
         enrolled: false,
         completed: false,
         claimed: false,
         tasks: vec![Task {
            kind: TaskKind::Desktop,
            applications: Vec::new(),
            target: Some(900.0),
            reported: None,
         }],
         join: Requirement::All,
         rewards: vec!["100 Orbs".to_owned()],
         reward_types: vec!["orbs"],
      }
   }

   #[test]
   fn acceptance_and_reward_are_reported_as_distinct_states() {
      let mut quest = quest();
      assert_eq!(quest.id, 123);
      assert_eq!(quest.name, "Sample quest");
      assert_eq!(quest.join, Requirement::All);
      assert_eq!(quest.rewards, ["100 Orbs"]);
      assert_eq!(quest.status(9_000), Status::Available);
      assert_eq!(quest.status(9_000).label(), "Available to accept");
      quest.enrolled = true;
      assert_eq!(quest.status(9_000), Status::Accepted);
      assert_eq!(quest.status(10_000), Status::Ended);
      quest.tasks[0].reported = Some(900.0);
      assert_eq!(quest.status(9_000), Status::Accepted);
      quest.completed = true;
      assert_eq!(quest.status(10_000), Status::RewardReady);
      quest.claimed = true;
      assert_eq!(quest.status(10_000), Status::Claimed);
      assert!(!quest.status(10_000).waiting());
   }

   #[test]
   fn completed_rewards_expire_at_claim_deadline() {
      let mut quest = quest();
      quest.completed = true;
      quest.reward_expires = Some(20_000);
      assert_eq!(quest.status(10_000), Status::RewardReady);
      assert!(quest.status(19_999).waiting());
      assert_eq!(quest.status(20_000), Status::Ended);
      assert!(!quest.status(20_000).waiting());
      quest.claimed = true;
      assert_eq!(quest.status(20_000), Status::Claimed);
   }

   #[test]
   fn deadline_text_and_actions_follow_the_current_quest_phase() {
      let mut quest = quest();
      quest.reward_expires = Some(20_000);
      assert_eq!(quest.deadline(), Some(Deadline::Task(10_000)));
      assert_eq!(quest.deadline().unwrap().label(9_999), "Task ends");
      assert_eq!(quest.status(9_999).ignore_action(false), Some(true));
      assert_eq!(quest.deadline().unwrap().label(10_000), "Task ended");
      assert_eq!(quest.status(10_000).ignore_action(false), None);
      assert_eq!(quest.status(10_000).ignore_action(true), Some(false));
      quest.completed = true;
      assert_eq!(quest.deadline(), Some(Deadline::Claim(20_000)));
      assert_eq!(quest.deadline().unwrap().label(19_999), "Claim by");
      assert_eq!(quest.deadline().unwrap().label(20_000), "Claim deadline passed");
      quest.claimed = true;
      assert_eq!(quest.deadline(), None);
      assert_eq!(quest.status(20_000).ignore_action(false), None);
   }

   #[test]
   fn next_local_redraw_tracks_task_and_reward_boundaries() {
      let task = quest();
      let mut reward = quest();
      reward.completed = true;
      reward.reward_expires = Some(20_000);
      let mut claimed = quest();
      claimed.claimed = true;
      claimed.expires = Some(5_000);
      let quests = [task, reward, claimed];
      assert_eq!(logic::polling_delay(0.0), None);
      assert_eq!(logic::next_redraw(&quests, None, 0), Some(10_000));
      assert_eq!(logic::next_redraw(&quests, Some(15_000), 10_000), Some(15_000));
      assert_eq!(logic::next_redraw(&quests, Some(15_000), 15_000), Some(20_000));
      assert_eq!(logic::next_redraw(&quests, None, 20_000), None);
      assert_eq!(logic::next_redraw(&[], Some(21_000), 20_000), Some(21_000));
   }

   #[test]
   fn refresh_is_available_after_backoff_even_without_polling() {
      assert_eq!(RefreshControl::at(true, 0, 50), RefreshControl::Refreshing);
      assert_eq!(RefreshControl::at(true, 100, 50).label(), "Refreshing…");
      assert_eq!(RefreshControl::at(false, 100, 99), RefreshControl::Paused);
      assert_eq!(RefreshControl::at(false, 100, 100), RefreshControl::Ready);
   }

   #[test]
   fn replies_and_backoff_belong_to_the_account_generation() {
      let mut scope = logic::Account::default();
      assert!(scope.switch(Some(1)));
      let request = scope.request().unwrap();
      assert!(request.matches_owner(Some(1)));
      assert!(!request.matches_owner(Some(2)));
      assert!(!request.matches_owner(None));
      scope.next_allowed = logic::retry_at(200, Some(10.0));
      assert!(!scope.switch(Some(1)));
      assert_eq!(scope.request(), Some(request));
      assert_eq!(scope.next_allowed, 10_200);
      assert!(scope.switch(Some(2)));
      assert_eq!(scope.next_allowed, 0);
      assert_ne!(scope.request(), Some(request));
      assert!(scope.switch(Some(1)));
      assert_ne!(scope.request(), Some(request));
      assert!(scope.switch(None));
      assert_eq!(scope.request(), None);
   }

   #[test]
   fn legacy_ignored_preferences_are_bound_once() {
      let legacy = "123, invalid, 17, 123";
      assert!(logic::legacy_ignored_for(legacy, 1).is_empty());
      let bound = logic::bind_legacy_ignored(legacy, 1).unwrap();
      assert_eq!(logic::legacy_ignored_for(&bound, 1), "17, 123");
      assert!(logic::legacy_ignored_for(&bound, 2).is_empty());
      assert_eq!(logic::bind_legacy_ignored(&bound, 2), None);
      assert_ne!(logic::ignored_key(1), logic::ignored_key(2));
   }

   #[test]
   fn session_start_retries_are_bounded() {
      assert_eq!(logic::session_retry_delay(0), Some(1_000));
      assert_eq!(logic::session_retry_delay(1), Some(3_000));
      assert_eq!(logic::session_retry_delay(2), Some(10_000));
      assert_eq!(logic::session_retry_delay(3), None);
      assert_eq!(logic::session_retry_delay(usize::MAX), None);
   }

   #[test]
   fn stream_seconds_fill_only_a_missing_stream_sample() {
      assert_eq!(logic::reported_progress(TaskKind::Stream, None, Some(225.0)), Some(225.0));
      assert_eq!(logic::reported_progress(TaskKind::Stream, Some(0.0), Some(225.0)), Some(0.0));
      assert_eq!(logic::reported_progress(TaskKind::Stream, Some(18.0), Some(225.0)), Some(18.0));
      assert_eq!(logic::reported_progress(TaskKind::Stream, None, Some(-1.0)), None);
      assert_eq!(logic::reported_progress(TaskKind::Desktop, None, Some(225.0)), None);
   }

   #[test]
   fn progress_uses_only_discord_measurements() {
      let mut quest = quest();
      let task = &mut quest.tasks[0];
      assert_eq!(task.progress(), ("Target 15 min · No progress reported".to_owned(), None));
      task.reported = Some(225.0);
      assert_eq!(task.progress(), ("3 min 45 sec of 15 min".to_owned(), Some(0.25)));
      task.reported = Some(950.0);
      assert_eq!(task.progress(), ("15 min 50 sec of 15 min".to_owned(), Some(1.0)));
      task.reported = Some(-1.0);
      assert_eq!(task.progress().1, None);
      task.reported = Some(0.0);
      task.target = Some(f64::INFINITY);
      assert_eq!(task.progress(), ("0 sec reported".to_owned(), None));
   }

   #[test]
   fn timed_progress_distinguishes_zero_from_partial_seconds() {
      let mut task = Task {
         kind: TaskKind::Video, applications: Vec::new(), target: Some(2.0), reported: Some(0.0),
      };
      assert_eq!(task.progress(), ("0 sec of 2 sec".to_owned(), Some(0.0)));
      task.reported = Some(0.5);
      assert_eq!(task.progress(), ("0.5 sec of 2 sec".to_owned(), Some(0.25)));
      task.reported = Some(60.25);
      assert_eq!(task.progress().0, "1 min 0.25 sec of 2 sec");
   }

   #[test]
   fn achievement_counts_are_kept_separate_from_timed_tasks() {
      let task = Task {
         kind: TaskKind::ActivityAchievement,
         applications: vec!["Sample Activity".to_owned()],
         target: Some(3.0),
         reported: Some(1.0),
      };
      assert_eq!(task.progress().0, "1 of 3");
      assert_eq!(task.applications, ["Sample Activity"]);
      assert_eq!(task.kind.label(), "Earn the Discord Activity achievement");
      assert_eq!(TaskKind::read("WATCH_VIDEO_ON_MOBILE"), TaskKind::MobileVideo);
      assert_eq!(TaskKind::read("FUTURE_TASK"), TaskKind::Other);
      assert_eq!(Requirement::read(Some("OR")), Requirement::Any);
      assert_eq!(Requirement::read(None), Requirement::Unknown);
   }

   #[test]
   fn count_filter_matches_one_reward_and_one_task() {
      let mut quest = quest();
      assert!(quest.counted(&logic::count_filter(logic::COUNTED_TYPES)));
      assert!(!quest.counted(&logic::count_filter("orbs, WATCH_VIDEO")));
      assert!(!quest.counted(&logic::count_filter("nitro, PLAY_ON_DESKTOP")));
      quest.tasks.clear();
      assert!(quest.counted(&logic::count_filter("orbs, other")));
      assert_eq!(logic::reward_type(Some(4.0)), "orbs");
      assert_eq!(logic::ignored_ids("123, invalid, 17, 123").into_iter().collect::<Vec<_>>(),
         vec![17, 123]);
      let counted = logic::count_type(logic::COUNTED_TYPES, "orbs", false);
      assert!(!logic::count_filter(&counted).contains("orbs"));
      let counted = logic::count_type(&counted, "orbs", true);
      assert_eq!(logic::count_filter(logic::COUNTED_TYPES), logic::count_filter(&counted));
      assert_eq!(logic::TYPE_CHOICES.len(), logic::count_filter(&counted).len());
   }

   #[test]
   fn deadlines_agree_across_utc_offsets_and_validate_dates() {
      let utc = logic::timestamp_ms("2024-02-29T00:00:00.123Z");
      assert_eq!(utc, Some(1_709_164_800_123));
      assert_eq!(logic::timestamp_ms("2024-02-28T19:00:00.12345-05:00"), utc);
      assert_eq!(logic::timestamp_ms("2024-02-29T08:00:00.123+08:00"), utc);
      assert_eq!(logic::timestamp_ms("2023-02-29T00:00:00Z"), None);
      assert_eq!(logic::timestamp_ms("2024-02-29T00:00:00.+00:00"), None);
      assert_eq!(logic::timestamp_ms("2024-02-29T00:00:00+0x:00"), None);
   }

   #[test]
   fn polling_can_be_disabled_and_rate_limits_win_over_manual_refresh() {
      assert_eq!(logic::polling_delay(0.0), None);
      assert_eq!(logic::polling_delay(f64::NAN), None);
      assert_eq!(logic::polling_delay(1.0), Some(1_800_000));
      assert_eq!(logic::polling_delay(48_000.0), Some(43_200_000));
      assert_eq!(logic::retry_at(2_000, Some(2.5)), 4_500);
      assert_eq!(logic::retry_at(2_000, None), 62_000);
   }
}
