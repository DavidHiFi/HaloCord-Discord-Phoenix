//! Quest Completer: finishes Discord quests for you once you accept them. Video
//! quests report their watch progress the way the player does, and play quests
//! send the same heartbeats a running game would. Ported from TestCord's
//! Questify auto-complete, with its quest button menu, notices and progress.

mod logic;

use std::{
   cell::RefCell,
   collections::{
      BTreeMap,
      BTreeSet,
      VecDeque,
   },
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use logic::{
   Kind,
   Process,
   Rng,
   Stage,
   Tone,
   Video,
};
use sunbird::plugin::{
   discord::{
      Endpoint,
      Interceptor,
      Method,
      Pattern,
      Request,
      RequestError,
      Route,
      get,
      observe,
   },
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   entities::Body,
   host::{
      current_user,
      defer,
      now,
      sleep,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   settings,
   storage,
   types::{
      Icon,
      Place,
   },
   ui::{
      Align,
      Button,
      ButtonStyle,
      Checkbox,
      Choice as MenuRow,
      Component,
      Dialog,
      DialogSize,
      Mounted,
      Node,
      Progress,
      Scroll,
      Space,
      Stack,
      Text,
      TextStyle,
      UiError,
      choose,
      mount,
      notify,
      open_dialog,
      open_sunbird_settings,
      open_url,
      play_sound,
      toast,
   },
};
use sunbird::plugin::settings::Value as SettingValue;
use sunbird_sdk::Slot;

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Sound {
   #[choice(value = "chime", label = "Chime")]
   Chime,
   #[choice(value = "bop", label = "Bop")]
   Bop,
   #[choice(value = "fanfare", label = "Fanfare")]
   Fanfare,
   #[choice(value = "none", label = "No sound")]
   None,
}

impl Sound {
   const fn tone(self) -> Option<Tone> {
      match self {
         Self::Chime => Some(Tone::Chime),
         Self::Bop => Some(Tone::Bop),
         Self::Fanfare => Some(Tone::Fanfare),
         Self::None => None,
      }
   }
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum ButtonDisplay {
   #[choice(value = "always", label = "Always")]
   Always,
   #[choice(value = "unclaimed", label = "Only when quests are waiting")]
   Unclaimed,
   #[choice(value = "never", label = "Never")]
   Never,
}

/// How the quest button shows the count, as the original's indicator.
#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Indicator {
   #[choice(value = "both", label = "Badge and pill")]
   Both,
   #[choice(value = "badge", label = "Badge")]
   Badge,
   #[choice(value = "pill", label = "Pill")]
   Pill,
   #[choice(value = "none", label = "None")]
   None,
}

/// What pressing the server-list button does. The original split this over
/// left, middle and right clicks; Sunbird buttons only take a press, so the
/// right-click menu is one of the choices.
#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum ButtonAction {
   #[choice(value = "open-quests", label = "Open Quests")]
   OpenQuests,
   #[choice(value = "context-menu", label = "Quest menu")]
   Menu,
   #[choice(value = "show-quests", label = "Show Quests")]
   ShowQuests,
   #[choice(value = "queue-all", label = "Queue All Quests")]
   QueueAll,
   #[choice(value = "plugin-settings", label = "Plugin Settings")]
   PluginSettings,
   #[choice(value = "nothing", label = "Nothing")]
   Nothing,
}

/// Discord's Quests page, the original button's `/quest-home`.
const QUEST_PAGE: &str = "discord://-/quest-home";

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "watchVideo",
      title = "Video quests",
      description = "Finish quests that ask you to watch a video",
      default = true
   )]
   video:        bool,
   #[setting(
      key = "watchVideoOnMobile",
      title = "Phone video quests",
      description = "Finish video quests meant for the phone app from here too",
      default = true
   )]
   mobile_video: bool,
   #[setting(
      key = "playOnDesktop",
      title = "Play quests",
      description = "Finish quests that ask you to play a game on your PC",
      default = true
   )]
   desktop:      bool,
   #[setting(
      key = "playOnXbox",
      title = "Xbox quests",
      description = "Finish quests that ask you to play on Xbox",
      default = true
   )]
   xbox:         bool,
   #[setting(
      key = "playOnPlaystation",
      title = "PlayStation quests",
      description = "Finish quests that ask you to play on PlayStation",
      default = true
   )]
   playstation:  bool,
   #[setting(
      key = "playActivity",
      title = "Activity quests",
      description = "Finish quests that ask you to play an activity in a call",
      default = true
   )]
   activity:     bool,
   #[setting(
      key = "achievementActivity",
      title = "Achievement quests",
      description = "Finish activity quests that ask for an achievement while you play",
      default = true
   )]
   achievement:  bool,
   #[setting(
      key = "completeVideoQuestsQuicker",
      title = "Finish videos quicker",
      description = "Counts the time since you accepted a video quest and ends 24 seconds early, \
                     as Discord allows",
      default = true
   )]
   quicker:      bool,
   #[setting(
      key = "autoCompleteQuestsSimultaneously",
      title = "Run quests side by side",
      description = "Work on every accepted quest at once. Off finishes them one after another",
      default = true
   )]
   together:     bool,
   #[setting(
      key = "resumeInterruptedQuests",
      title = "Pick up after a restart",
      description = "Carry on with quests that were still running when Discord closed, if that \
                     was less than an hour ago",
      default = true
   )]
   resume:       bool,
   #[setting(
      key = "autoCompleteQuests",
      title = "Finish every accepted quest",
      description = "Finish every quest this plugin can that counts under Counted quest types, \
                     accepting the ones you have not accepted yet. Off finishes only the quests \
                     you accept from now on",
      default = true
   )]
   all_accepted: bool,
   #[setting(
      key = "autoEnrollQuests",
      title = "Accept new quests for me",
      description = "Accepts each quest Discord offers that this plugin can finish and that \
                     counts under Counted quest types",
      default = true
   )]
   enroll:       bool,
   #[setting(
      key = "questFetchInterval",
      title = "Check for quests every (seconds)",
      description = "How often to look for new quests, from 1800 (half an hour) to 43200 (12 \
                     hours)",
      default = 1800.0
   )]
   interval:     f64,
   #[setting(
      key = "notifyOnNewQuests",
      title = "Banner for new quests",
      description = "Shows a notice when new quests show up",
      default = true
   )]
   new_banner:   bool,
   #[setting(
      key = "newQuestAlertSound",
      title = "New quest sound",
      description = "Sound played when a new quest shows up. No sound turns it off",
      default = Sound::Chime
   )]
   new_sound:    Sound,
   #[setting(
      key = "newQuestAlertVolume",
      title = "New quest volume",
      description = "From 0 to 100",
      default = 100.0
   )]
   new_volume:   f64,
   #[setting(
      key = "notifyOnNewExcludedQuests",
      title = "Banner for new excluded quests",
      description = "Discord leaves some quests out of your list because of your region or \
                     device. Looks them up and shows a notice for new ones",
      default = false
   )]
   excluded_banner: bool,
   #[setting(
      key = "newExcludedQuestAlertSound",
      title = "New excluded quest sound",
      description = "Sound played when a new excluded quest shows up. No sound turns it off",
      default = Sound::None
   )]
   excluded_sound: Sound,
   #[setting(
      key = "newExcludedQuestAlertVolume",
      title = "New excluded quest volume",
      description = "From 0 to 100",
      default = 100.0
   )]
   excluded_volume: f64,
   #[setting(
      key = "notifyOnQuestComplete",
      title = "Tell me when a quest is done",
      description = "Shows a banner when a quest is ready to claim",
      default = true
   )]
   done_notify:  bool,
   #[setting(
      key = "questCompletedAlertSound",
      title = "Quest done sound",
      description = "Sound played when a quest is ready to claim. No sound turns it off",
      default = Sound::Bop
   )]
   done_sound:   Sound,
   #[setting(
      key = "questCompletedAlertVolume",
      title = "Quest done volume",
      description = "From 0 to 100",
      default = 100.0
   )]
   done_volume:  f64,
   #[setting(
      key = "ignoredQuestIDs",
      title = "Quests to leave alone",
      description = "Quest ids this plugin never finishes, accepts or counts, separated by commas",
      default = ""
   )]
   ignored:      String,
   #[setting(
      key = "pauseCompleting",
      title = "Pause finishing quests",
      description = "Stops starting new quests on its own. Quests already running carry on",
      default = false
   )]
   pause_complete: bool,
   #[setting(
      key = "pauseAccepting",
      title = "Pause accepting quests",
      description = "Stops accepting new quests for you",
      default = false
   )]
   pause_enroll: bool,
   #[setting(
      key = "muteNotices",
      title = "Mute all notices",
      description = "Silences every banner, toast and sound from this plugin",
      default = false
   )]
   mute:         bool,
   #[setting(
      key = "claimRewards",
      title = "Claim finished rewards",
      description = "Asks Discord to claim a reward once its quest is finished. Discord may ask for a captcha, \
                     in which case the claim fails and you claim it yourself",
      default = false
   )]
   claim:        bool,
   #[setting(
      key = "warnHiddenQuests",
      title = "Warn when quests look hidden",
      description = "Shows a notice when the quest list empties while quests you could finish were there, \
                     which is what another quest plugin's Hide setting does",
      default = true
   )]
   warn_hidden:  bool,
   #[setting(
      key = "questButtonDisplay",
      title = "Server list quest button",
      description = "Shows the quest button under Home in the server list",
      default = ButtonDisplay::Always
   )]
   quest_button_display: ButtonDisplay,
   #[setting(
      key = "questButtonIndicator",
      title = "Quest button count",
      description = "How the button shows the number of unclaimed quests: a badge with the number, \
                     a lit pill, both or neither",
      default = Indicator::Both
   )]
   quest_button_indicator: Indicator,
   #[setting(
      key = "questButtonIncludedTypes",
      title = "Counted quest types",
      description = "Reward and task types the button counts, new-quest notices mention and \
                     auto-accept takes. Pick them with Choose Counted Types in the quest menu",
      default = logic::ALL_TYPES
   )]
   included:     String,
   #[setting(
      key = "questButtonLeftClickAction",
      title = "Quest button click",
      description = "What pressing the quest button does. Quest menu is the original's right-click \
                     menu, Show Quests lists quests with their progress and buttons",
      default = ButtonAction::OpenQuests
   )]
   quest_button_left_click_action: ButtonAction,
}

impl Options {
   fn allows(&self, task: &str) -> bool {
      match task {
         "WATCH_VIDEO" => self.video,
         "WATCH_VIDEO_ON_MOBILE" => self.mobile_video,
         "PLAY_ON_DESKTOP" | "PLAY_ON_DESKTOP_V2" => self.desktop,
         "PLAY_ON_XBOX" => self.xbox,
         "PLAY_ON_PLAYSTATION" => self.playstation,
         "PLAY_ACTIVITY" => self.activity,
         "ACHIEVEMENT_IN_ACTIVITY" => self.achievement,
         _ => false,
      }
   }
}

/// What a callback is for. Rows of the quests dialog and the type picker
/// carry their index.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hook {
   Enroll,
   List,
   Poll,
   Run,
   Queue,
   Button,
   Close,
   Dialog,
   Row(u32),
   Type(u32),
}

const ROW_BASE: u32 = 1_000;
const TYPE_BASE: u32 = 2_000;

impl From<Hook> for u32 {
   fn from(tag: Hook) -> Self {
      match tag {
         Hook::Enroll => 0,
         Hook::List => 1,
         Hook::Poll => 2,
         Hook::Run => 3,
         Hook::Queue => 4,
         Hook::Button => 5,
         Hook::Close => 6,
         Hook::Dialog => 7,
         Hook::Row(at) => ROW_BASE + at,
         Hook::Type(at) => TYPE_BASE + at,
      }
   }
}

impl TryFrom<u32> for Hook {
   type Error = u32;

   fn try_from(tag: u32) -> Result<Self, u32> {
      Ok(match tag {
         0 => Self::Enroll,
         1 => Self::List,
         2 => Self::Poll,
         3 => Self::Run,
         4 => Self::Queue,
         5 => Self::Button,
         6 => Self::Close,
         7 => Self::Dialog,
         at if (ROW_BASE..TYPE_BASE).contains(&at) => Self::Row(at - ROW_BASE),
         at if (TYPE_BASE..TYPE_BASE + 100).contains(&at) => Self::Type(at - TYPE_BASE),
         other => return Err(other),
      })
   }
}

/// One quest as the quests dialog shows it.
struct Row {
   id:         u64,
   name:       String,
   task:       Option<String>,
   target:     f64,
   quick:      bool,
   stored:     f64,
   enrolled:   Option<u64>,
   completed:  bool,
   orbs:       Option<u64>,
   reward:     Option<String>,
   subtitle:   Node,
   bar:        Option<Node>,
   button:     Node,
}

/// The open quests dialog or type picker. Dropping it closes it.
struct Open {
   _dialog: Mounted,
   _root:   Vec<Node>,
   rows:    Vec<Row>,
   boxes:   Vec<Node>,
}

#[derive(Default)]
struct State {
   generation: u64,
   poll:       u64,
   active:     BTreeSet<u64>,
   queue:      VecDeque<u64>,
   draining:   bool,
   queueing:   bool,
   resuming:   BTreeSet<u64>,
   stopping:   BTreeSet<u64>,
   progress:   BTreeMap<u64, f64>,
   failed:     BTreeSet<u64>,
   blocked:    u64,
   touched:    u64,
   _hooks:     Vec<Interceptor>,
   count:      usize,
   drawn:      Option<(String, bool)>,
   button:     Option<(Node, Mounted)>,
   open:       Option<Open>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::default();
}

fn log(text: &str) {
   write(Level::Info, &format!("quest completer: {text}"));
}

fn field(value: &Value, path: &[&str]) -> Option<Value> {
   let (first, rest) = path.split_first()?;
   let next = value.get(first)?;
   if rest.is_empty() {
      Some(next)
   } else {
      field(&next, rest)
   }
}

fn text(value: &Value, path: &[&str]) -> Option<String> {
   field(value, path)?.text().filter(|text| !text.is_empty())
}

fn number(value: &Value, path: &[&str]) -> Option<f64> {
   field(value, path)?.number()
}

fn quest_id(quest: &Value) -> Option<u64> {
   text(quest, &["id"])
      .and_then(|id| id.parse().ok())
      .or_else(|| field(quest, &["id"]).and_then(|id| id.unsigned()))
}

fn quest_name(config: &Value) -> String {
   text(config, &["messages", "quest_name"]).unwrap_or_else(|| "A quest".to_owned())
}

fn time_at(quest: &Value, path: &[&str]) -> Option<u64> {
   text(quest, path).and_then(|at| logic::parse_time(&at))
}

fn expired(quest: &Value) -> bool {
   time_at(quest, &["config", "expires_at"]).is_some_and(|expires| expires <= now())
}

fn claimed(quest: &Value) -> bool {
   text(quest, &["user_status", "claimed_at"]).is_some()
}

fn current(generation: u64) -> bool {
   STATE.with_borrow(|state| state.generation == generation)
}

/// Whether quest `id` should keep going: same session, not stopped by hand.
fn alive(id: u64, generation: u64) -> bool {
   STATE.with_borrow(|state| state.generation == generation && !state.stopping.contains(&id))
}

fn polling(poll: u64) -> bool {
   STATE.with_borrow(|state| state.poll == poll)
}

fn volume(percent: f64) -> u8 {
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped to 0..=100"
   )]
   let volume = percent.clamp(0.0, 100.0).round() as u8;
   volume
}

fn ring(mute: bool, sound: Sound, percent: f64) {
   if mute {
      return;
   }
   if let Some(tone) = sound.tone() {
      let _ = play_sound(Some(&logic::wav(tone)), volume(percent));
   }
}

/// Whether `config` counts under the counted quest types.
fn counted(options: &Options, config: &Value) -> bool {
   let rewards = field(config, &["rewards_config", "rewards"])
      .map(|list| list.items())
      .unwrap_or_default()
      .iter()
      .map(|reward| {
         if number(reward, &["orb_quantity"]).is_some_and(|amount| amount.is_finite() && amount > 0.0) {
            return 4;
         }
         number(reward, &["type"])
            .and_then(|kind| {
               logic::REWARD_TYPES
                  .iter()
                  .find(|(number, ..)| (f64::from(*number) - kind).abs() < 0.5)
                  .map(|(number, ..)| *number)
            })
            .unwrap_or(0)
      })
      .collect::<Vec<_>>();
   let tasks = field(config, &["task_config_v2", "tasks"])
      .or_else(|| field(config, &["task_config", "tasks"]))
      .map(|tasks| tasks.entries().into_iter().map(|(name, _)| name).collect::<Vec<_>>())
      .unwrap_or_default();
   let tasks = tasks.iter().map(String::as_str).collect::<Vec<_>>();
   logic::included(&options.included, &rewards, &tasks)
}

// --- remembered quest ids
// ------------------------------------------------------------------

fn key(name: &str) -> Option<String> {
   current_user().map(|me| format!("{name}:{me}"))
}

fn load_ids(name: &str) -> Vec<u64> {
   key(name)
      .and_then(|key| storage::get(&key))
      .map(|text| logic::id_list(&text))
      .unwrap_or_default()
}

fn save_ids(name: &str, ids: &[u64]) {
   if let Some(key) = key(name) {
      let _ = storage::set(&key, &logic::id_text(ids));
   }
}

fn remember(name: &str, id: u64, keep: bool) {
   let mut ids = load_ids(name);
   ids.retain(|&have| have != id);
   if keep {
      ids.push(id);
   }
   save_ids(name, &ids);
}

/// Notes the time quests were last seen running, at most once a minute, so
/// a restart within the hour picks them up again.
fn touch_running(force: bool) {
   let at = now();
   let due = STATE.with_borrow_mut(|state| {
      let due = force || at.saturating_sub(state.touched) >= 60_000;
      if due {
         state.touched = at;
      }
      due
   });
   if due && let Some(key) = key("runningAt") {
      let _ = storage::set(&key, &at.to_string());
   }
}

fn remember_running(id: u64, running: bool) {
   remember("running", id, running);
   if running {
      touch_running(true);
   }
}

fn resume_fresh() -> bool {
   let saved = key("runningAt")
      .and_then(|key| storage::get(&key))
      .and_then(|text| text.parse::<u64>().ok());
   logic::resume_fresh(saved, now())
}

// --- talking to Discord
// --------------------------------------------------------------------

/// The whole `/quests/@me` answer: `quests` and `excluded_quests`.
async fn quest_page() -> Option<Value> {
   let mut attempt = 0;
   let mut limited = 0;
   loop {
      match get("/quests/@me".to_owned()).await {
         Ok(response) if (200..300).contains(&response.status) => {
            return Value::parse(&response.body);
         },
         // Many quests starting at once all ask for the list; a 429 here used
         // to make each of them give up without a word.
         Ok(response) if response.status == 429 => {
            let retry_after = Value::parse(&response.body)
               .and_then(|json| json.get("retry_after"))
               .and_then(|value| value.number());
            let Some(wait) = logic::list_retry_ms(limited, retry_after) else {
               log("quest list refused (HTTP 429) three times");
               return None;
            };
            limited += 1;
            sleep(wait).await;
         },
         Ok(response) => {
            log(&format!("quest list refused (HTTP {})", response.status));
            return None;
         },
         Err(RequestError::NoSessionYet) => {
            let Some(delay) = logic::session_retry_delay(attempt) else {
               log("quest list waiting for Discord session");
               return None;
            };
            attempt += 1;
            sleep(delay).await;
         },
         Err(err) => {
            log(&format!("quest list failed: {}", err.name()));
            return None;
         },
      }
   }
}

fn quests_of(page: Option<&Value>) -> Vec<Value> {
   page
      .and_then(|page| page.get("quests"))
      .map(|list| list.items())
      .unwrap_or_default()
}

async fn quests() -> Vec<Value> {
   quests_of(quest_page().await.as_ref())
}

async fn quest(id: u64) -> Option<Value> {
   quests().await.into_iter().find(|quest| quest_id(quest) == Some(id))
}

/// Sends `body` to `/quests/{id}/{what}` up to three times, 2.5 seconds apart,
/// and gives back the quest status Discord answers with.
async fn post(id: u64, what: &str, body: String) -> Option<Value> {
   for attempt in 1..=3 {
      let request = Write {
         method: WriteMethod::Post,
         path:   format!("/quests/{id}/{what}"),
         body:   Some(body.clone()),
      };
      let wait = match send(request).await {
         Ok(response) if (200..300).contains(&response.status) => {
            let json = Value::parse(&response.body)?;
            return Some(json.get("user_status").unwrap_or(json));
         },
         Ok(response) => {
            log(&format!(
               "{what} for quest {id} refused (HTTP {}), try {attempt} of 3",
               response.status
            ));
            let retry_after = Value::parse(&response.body)
               .and_then(|json| json.get("retry_after"))
               .and_then(|value| value.number());
            logic::retry_wait_ms(response.status, attempt, retry_after)
         },
         Err(err) => {
            log(&format!(
               "{what} for quest {id} failed: {}, try {attempt} of 3",
               err.name()
            ));
            logic::retry_wait_ms(0, attempt, None)
         },
      };
      if wait == 0 {
         break;
      }
      sleep(u32::try_from(wait).unwrap_or(2_500)).await;
   }
   None
}

fn completed(status: &Value) -> bool {
   text(status, &["completed_at"]).is_some()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Enrolled {
   Yes,
   Limited,
   Failed,
}

/// Accepts quest `id` once. A rate limit blocks accepting until Discord's
/// `retry_after` runs out; a failure is toasted as the original does.
async fn enroll(id: u64, name: &str) -> Enrolled {
   if STATE.with_borrow(|state| state.blocked > now()) {
      return Enrolled::Limited;
   }
   let request = Write {
      method: WriteMethod::Post,
      path:   format!("/quests/{id}/enroll"),
      body:   Some("{\"location\":11,\"is_targeted\":false,\"metadata_raw\":null}".to_owned()),
   };
   let (outcome, status) = match send(request).await {
      Ok(response) if (200..300).contains(&response.status) => (Enrolled::Yes, response.status),
      Ok(response) if response.status == 429 => {
         let retry_after = Value::parse(&response.body)
            .and_then(|json| json.get("retry_after"))
            .and_then(|value| value.number());
         let until = now() + logic::rate_limit_ms(retry_after);
         STATE.with_borrow_mut(|state| state.blocked = until);
         (Enrolled::Limited, 429)
      },
      Ok(response) => (Enrolled::Failed, response.status),
      Err(err) => {
         log(&format!("accepting quest {id} failed: {}", err.name()));
         (Enrolled::Failed, 0)
      },
   };
   if outcome == Enrolled::Yes {
      remember("stopped", id, false);
      log(&format!("accepted {name}"));
   } else {
      log(&format!("accepting {name} refused (HTTP {status})"));
      if !Options::load().mute {
         toast(&logic::enroll_failed_text(name, outcome == Enrolled::Limited));
      }
   }
   outcome
}

// --- claiming rewards
// ---------------------------------------------------------------------

/// Claims a finished quest's reward once, when the setting is on. Discord can
/// answer with a captcha demand, so a failure is only logged.
async fn claim_if_done(options: &Options, quest: &Value) {
   if !options.claim {
      return;
   }
   let Some(id) = quest_id(quest) else {
      return;
   };
   let done = text(quest, &["user_status", "completed_at"]).is_some();
   let tried = load_ids("claiming").contains(&id);
   if !logic::should_claim(true, done, claimed(quest), tried) {
      return;
   }
   remember("claiming", id, true);
   let name = field(quest, &["config"]).map_or_else(|| "A quest".to_owned(), |config| quest_name(&config));
   let request = Write {
      method: WriteMethod::Post,
      path:   format!("/quests/{id}/claim-reward"),
      body:   None,
   };
   match send(request).await {
      Ok(response) if (200..300).contains(&response.status) => {
         log(&format!("claimed the reward for {name}"));
      },
      Ok(response) => {
         log(&format!(
            "claiming {name} refused (HTTP {}); claim it yourself",
            response.status
         ));
      },
      Err(err) => {
         log(&format!(
            "claiming {name} failed: {}; claim it yourself",
            err.name()
         ));
      },
   }
}

// --- a quest list that another plugin may have hidden
// ------------------------------------------------

/// Warns once when the quest list empties right after it held quests still
/// worth finishing. Another quest plugin's Hide setting is the likely cause:
/// settings are private to each plugin, so the completer cannot read it.
fn warn_if_hidden(options: &Options, list: &[Value]) {
   if !options.warn_hidden {
      return;
   }
   let Some(me) = current_user() else {
      return;
   };
   let key = format!("watch:{me}");
   let stored = storage::get(&key).unwrap_or_default();
   let worrying = logic::worrying(list.iter().filter_map(|quest| {
      let id = quest_id(quest)?;
      let done = text(quest, &["user_status", "completed_at"]).is_some()
         || claimed(quest)
         || expired(quest);
      Some((id, done))
   }));
   let (warn, next) = logic::hidden_warning(&stored, now(), list.len(), &worrying);
   let _ = storage::set(&key, &next);
   let listed = list.iter().filter_map(quest_id).collect::<Vec<_>>();
   let missing = logic::missing_ids(&load_ids("running"), &listed);
   let told = format!("told:{me}");
   let told_before = storage::get(&told).is_some_and(|value| value == "1");
   if !warn && missing.is_empty() {
      storage::delete(&told);
      return;
   }
   if told_before {
      return;
   }
   let _ = storage::set(&told, "1");
   log(&format!(
      "quests are missing from the list ({missing:?} running), maybe hidden by another quest \
       plugin's Hide setting"
   ));
   if !options.mute {
      notify(
         "Quests look hidden",
         Some(
            "Some quests are missing from the list. If another quest plugin's Hide is on, set it \
             to None so quests can be finished.",
         ),
         false,
      );
   }
}

// --- quest choice
// --------------------------------------------------------------------------

struct Plan {
   name:     String,
   task:     String,
   target:   f64,
   app:      Option<String>,
   enrolled: Option<u64>,
   progress: f64,
}

/// The task this plugin would run for `quest`, ignoring whether it is done,
/// expired or ignored.
fn task_plan(quest: &Value, options: &Options) -> Option<Plan> {
   let tasks = field(quest, &["config", "task_config_v2", "tasks"])
      .or_else(|| field(quest, &["config", "task_config", "tasks"]))?;
   let entries = tasks.entries();
   let and = text(quest, &["config", "task_config_v2", "join_operator"])
      .is_some_and(|op| op.eq_ignore_ascii_case("and"));
   if and && entries.len() > 1 {
      return None;
   }
   let names = entries
      .iter()
      .map(|(name, _)| name.as_str())
      .collect::<Vec<_>>();
   let task = logic::pick(&names, |ty| options.allows(ty))?.to_owned();
   let detail = tasks.get(&task)?;
   Some(Plan {
      name: field(quest, &["config"]).map_or_else(|| "A quest".to_owned(), |config| quest_name(&config)),
      target: number(&detail, &["target"])?,
      app: field(&detail, &["applications"])
         .and_then(|apps| apps.items().into_iter().next())
         .and_then(|app| {
            text(&app, &["id"])
               .or_else(|| field(&app, &["id"]).and_then(|id| id.unsigned()).map(|id| id.to_string()))
         })
         .or_else(|| {
            text(quest, &["config", "application", "id"]).or_else(|| {
               field(quest, &["config", "application", "id"])
                  .and_then(|id| id.unsigned())
                  .map(|id| id.to_string())
            })
         }),
      enrolled: time_at(quest, &["user_status", "enrolled_at"]),
      progress: number(quest, &["user_status", "progress", task.as_str(), "value"]).unwrap_or(0.0),
      task,
   })
}

fn plan(quest: &Value, options: &Options) -> Option<Plan> {
   if quest_id(quest).is_some_and(|id| logic::skipped(&options.ignored, id))
      || text(quest, &["user_status", "completed_at"]).is_some()
      || expired(quest)
   {
      return None;
   }
   task_plan(quest, options)
}

// --- running one quest
// ---------------------------------------------------------------------

fn seconds_since(at: u64) -> f64 {
   #[expect(
      clippy::cast_precision_loss,
      reason = "milliseconds since accepting fit easily"
   )]
   let seconds = now().saturating_sub(at) as f64 / 1000.0;
   seconds
}

fn show_progress(id: u64, progress: f64) {
   STATE.with_borrow_mut(|state| {
      state.progress.insert(id, progress);
   });
   touch_running(false);
   refresh_dialog();
}

async fn run_video(id: u64, plan: &Plan, generation: u64) -> bool {
   let options = Options::load();
   let elapsed = plan.enrolled.map_or(0.0, seconds_since);
   let mut video = Video::new(plan.target, options.quicker, elapsed, plan.progress);
   let mut rng = Rng::new(now() ^ id);
   show_progress(id, video.shown);
   if let Some(first) = video.opening(&mut rng)
      && !video.finished()
   {
      let status = post(id, "video-progress", format!("{{\"timestamp\":{first}}}")).await;
      if status.as_ref().is_some_and(completed) {
         return true;
      }
      if status.is_none() {
         return false;
      }
   }
   while !video.finished() {
      sleep(logic::VIDEO_TICK_MS).await;
      if !alive(id, generation) {
         return false;
      }
      let report = video.tick(f64::from(logic::VIDEO_TICK_MS) / 1000.0, &mut rng);
      show_progress(id, video.shown);
      if let Some(at) = report {
         match post(id, "video-progress", format!("{{\"timestamp\":{at}}}")).await {
            Some(status) if completed(&status) => return true,
            Some(_) => {},
            None => return false,
         }
      }
   }
   post(
      id,
      "video-progress",
      format!("{{\"timestamp\":{}}}", video.closing()),
   )
   .await
   .is_some_and(|status| completed(&status))
}

fn heartbeat_body(plan: &Plan, terminal: bool) -> String {
   match &plan.app {
      Some(app) => format!("{{\"application_id\":\"{app}\",\"terminal\":{terminal}}}"),
      None => format!("{{\"terminal\":{terminal}}}"),
   }
}

async fn run_play(id: u64, plan: &Plan, generation: u64) -> bool {
   show_progress(id, plan.progress);
   loop {
      let Some(status) = post(id, "heartbeat", heartbeat_body(plan, false)).await else {
         return false;
      };
      let progress = number(&status, &["progress", plan.task.as_str(), "value"])
         .or_else(|| number(&status, &["stream_progress_seconds"]))
         .unwrap_or(0.0);
      show_progress(id, progress);
      if completed(&status) || progress >= plan.target {
         let _ = post(id, "heartbeat", heartbeat_body(plan, true)).await;
         return true;
      }
      let wait = logic::heartbeat_wait_ms(progress, plan.target);
      sleep(u32::try_from(wait).unwrap_or(60_000)).await;
      if !alive(id, generation) {
         if current(generation) {
            // Stopped by hand: tell Discord the game closed, as the original does.
            let _ = post(id, "heartbeat", heartbeat_body(plan, true)).await;
         }
         return false;
      }
   }
}

fn stopped_by_hand(id: u64) -> bool {
   STATE.with_borrow(|state| state.stopping.contains(&id))
}

async fn complete(id: u64, generation: u64) {
   let options = Options::load();
   let Some(entry) = quest(id).await else {
      log(&format!("could not read quest {id}; the next check tries again"));
      return;
   };
   let over = text(&entry, &["user_status", "completed_at"]).is_some() || expired(&entry);
   let Some(plan) = task_plan(&entry, &options).filter(|_| !over) else {
      remember_running(id, false);
      return;
   };
   if plan.enrolled.is_none() {
      return;
   }
   remember_running(id, true);
   log(&format!(
      "starting {} ({}, target {})",
      plan.name, plan.task, plan.target
   ));
   let done = match logic::kind(&plan.task) {
      Some(Kind::Watch) => run_video(id, &plan, generation).await,
      Some(Kind::Play) => run_play(id, &plan, generation).await,
      None => false,
   };
   if !current(generation) {
      return;
   }
   remember_running(id, false);
   if stopped_by_hand(id) {
      log(&format!("stopped {} by hand", plan.name));
      return;
   }
   let options = Options::load();
   if done {
      log(&format!("finished {}", plan.name));
      if logic::notice(options.mute, options.done_notify) {
         let (title, body) = logic::done_text(&plan.name);
         notify(&title, Some(&body), false);
      }
      ring(options.mute, options.done_sound, options.done_volume);
      if options.claim
         && let Some(quest) = quest(id).await
      {
         claim_if_done(&options, &quest).await;
      }
   } else if !options.mute {
      notify(
         "Quest stopped",
         Some(&format!(
            "{} could not be finished. Discord said no",
            plan.name
         )),
         false,
      );
   }
}

async fn run(id: u64, generation: u64) {
   complete(id, generation).await;
   STATE.with_borrow_mut(|state| {
      state.active.remove(&id);
      state.stopping.remove(&id);
      state.progress.remove(&id);
   });
   refresh_button();
   refresh_dialog();
}

async fn drain(generation: u64) {
   loop {
      let next = STATE.with_borrow_mut(|state| {
         let next = state.queue.pop_front();
         if next.is_none() {
            state.draining = false;
         }
         next
      });
      let Some(id) = next else {
         return;
      };
      run(id, generation).await;
      if !current(generation) {
         return;
      }
   }
}

/// Starts finishing quest `id`. `manual` is a press by the user, which goes
/// ahead while finishing is paused and clears a stop made by hand.
fn start_with(id: u64, manual: bool) {
   let options = Options::load();
   if !manual && options.pause_complete {
      return;
   }
   if manual {
      remember("stopped", id, false);
   }
   let together = options.together;
   let (generation, first) = STATE.with_borrow_mut(|state| {
      if state.stopping.remove(&id) && state.active.contains(&id) {
         // Still winding down from a stop: it simply carries on.
         return (state.generation, None);
      }
      if !state.active.insert(id) {
         return (state.generation, None);
      }
      if together {
         return (state.generation, Some(Hook::Run));
      }
      state.queue.push_back(id);
      if state.draining {
         return (state.generation, None);
      }
      state.draining = true;
      (state.generation, Some(Hook::Queue))
   });
   match first {
      Some(Hook::Run) => defer(Hook::Run.into(), id),
      Some(_) => defer(Hook::Queue.into(), generation),
      None => {},
   }
   refresh_button();
   refresh_dialog();
}

/// The original's Stop Auto-Complete: a queued quest leaves the queue, a
/// running one ends at its next step, and neither starts again on its own.
fn stop(id: u64) {
   STATE.with_borrow_mut(|state| {
      if let Some(at) = state.queue.iter().position(|&queued| queued == id) {
         state.queue.remove(at);
         state.active.remove(&id);
      } else if state.active.contains(&id) {
         state.stopping.insert(id);
      }
   });
   remember("stopped", id, true);
   remember_running(id, false);
   log(&format!("stopping quest {id} by hand"));
   refresh_button();
   refresh_dialog();
}

// --- the server-list button
// ----------------------------------------------------------------

/// The quest glyph the original button wore, as drawn in the server list.
const QUEST_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path fill="currentColor" d="M7.5 21.7a8.95 8.95 0 0 1 9 0 1 1 0 0 0 1-1.73c-.6-.35-1.24-.64-1.9-.87.54-.3 1.05-.65 1.52-1.07a3.98 3.98 0 0 0 5.49-1.8.77.77 0 0 0-.24-.95 3.98 3.98 0 0 0-2.02-.76A4 4 0 0 0 23 10.47a.76.76 0 0 0-.71-.71 4.06 4.06 0 0 0-1.6.22 3.99 3.99 0 0 0 .54-5.35.77.77 0 0 0-.95-.24c-.75.36-1.37.95-1.77 1.67V6a4 4 0 0 0-4.9-3.9.77.77 0 0 0-.6.72 4 4 0 0 0 3.7 4.17c.89 1.3 1.3 2.95 1.3 4.51 0 3.66-2.75 6.5-6 6.5s-6-2.84-6-6.5c0-1.56.41-3.21 1.3-4.51A4 4 0 0 0 11 2.82a.77.77 0 0 0-.6-.72 4.01 4.01 0 0 0-4.9 3.96A4.02 4.02 0 0 0 3.73 4.4a.77.77 0 0 0-.95.24 3.98 3.98 0 0 0 .55 5.35 4 4 0 0 0-1.6-.22.76.76 0 0 0-.72.71l-.01.28a4 4 0 0 0 2.65 3.77c-.75.06-1.45.33-2.02.76-.3.22-.4.62-.24.95a4 4 0 0 0 5.49 1.8c.47.42.98.78 1.53 1.07-.67.23-1.3.52-1.91.87a1 1 0 1 0 1 1.73Z"/></svg>"#;

fn quest_button(label: &str, lit: bool) -> Component {
   Component::Button(Button {
      label: label.to_owned(),
      icon: Some(Icon::Svg(QUEST_SVG.to_owned())),
      style: ButtonStyle::Secondary,
      active: lit,
      disabled: false,
   })
}

/// Mounts, updates or removes the quest button under Home in the server list.
/// It shows the count of unclaimed quests that count, as the original's badge
/// and pill.
fn refresh_button() {
   let options = Options::load();
   let count = STATE.with_borrow(|state| state.count);
   let (badge, pill) = match options.quest_button_indicator {
      Indicator::Both => (true, true),
      Indicator::Badge => (true, false),
      Indicator::Pill => (false, true),
      Indicator::None => (false, false),
   };
   let visible = match options.quest_button_display {
      ButtonDisplay::Never => false,
      ButtonDisplay::Always => true,
      ButtonDisplay::Unclaimed => count > 0,
   };
   let drawn = visible.then(|| logic::indicator(badge, pill, count));
   STATE.with_borrow_mut(|state| {
      if state.drawn == drawn && state.button.is_some() == drawn.is_some() {
         return;
      }
      state.drawn.clone_from(&drawn);
      let Some((label, lit)) = drawn else {
         state.button = None;
         return;
      };
      let component = quest_button(&label, lit);
      if let Some((node, _)) = &state.button {
         let _ = node.update(&component);
         return;
      }
      match Node::create(Hook::Button.into(), &component)
         .and_then(|node| Ok((mount(Slot::ServerList.name(), &node)?, node)))
      {
         Ok((mounted, node)) => state.button = Some((node, mounted)),
         Err(err) => {
            state.drawn = None;
            log(&format!("no quest button in the server list: {}", err.name()));
         },
      }
   });
}

async fn press_button() {
   match Options::load().quest_button_left_click_action {
      ButtonAction::OpenQuests => open_quest_page(),
      ButtonAction::Menu => menu().await,
      ButtonAction::ShowQuests => show_quests().await,
      ButtonAction::QueueAll => complete_all_manual().await,
      ButtonAction::PluginSettings => {
         let _ = open_sunbird_settings(Some("hc-quest-completer"));
      },
      ButtonAction::Nothing => {},
   }
}

fn open_quest_page() {
   if open_url(QUEST_PAGE).is_err() {
      toast("Quest Completer: couldn't open the Quests page");
   }
}

fn sorted_by_expiry(list: &[Value]) -> Vec<&Value> {
   let mut sorted = list.iter().collect::<Vec<_>>();
   sorted.sort_by_key(|quest| time_at(quest, &["config", "expires_at"]).unwrap_or(u64::MAX));
   sorted
}

fn not_started(quest: &Value) -> bool {
   time_at(quest, &["config", "starts_at"]).is_some_and(|starts| starts > now())
}

/// The original's Queue All Quests: accepts and finishes every quest this
/// plugin can finish right now, soonest to expire first.
async fn complete_all_manual() {
   let options = Options::load();
   let list = quests().await;
   let active = STATE.with_borrow(|state| state.active.clone());
   let mut rows = Vec::new();
   let mut names = BTreeMap::new();
   for quest in sorted_by_expiry(&list) {
      let Some(id) = quest_id(quest) else {
         continue;
      };
      if active.contains(&id) || not_started(quest) {
         continue;
      }
      let enrolled = text(quest, &["user_status", "enrolled_at"]).is_some();
      if let Some(plan) = plan(quest, &options) {
         names.insert(id, plan.name);
         rows.push((id, enrolled, true));
      }
   }
   STATE.with_borrow_mut(|state| state.queueing = true);
   let mut started = 0;
   let mut accepted = 0;
   let mut failures = 0;
   let mut limited = false;
   for (id, enrolled) in logic::manual_starts(&rows) {
      if enrolled {
         start_with(id, true);
         started += 1;
         continue;
      }
      if limited || failures >= logic::MAX_ENROLL_FAILURES {
         continue;
      }
      sleep(1000).await;
      let name = names.get(&id).map_or("A quest", String::as_str);
      match enroll(id, name).await {
         Enrolled::Yes => {
            accepted += 1;
            start_with(id, true);
            started += 1;
         },
         Enrolled::Limited => limited = true,
         Enrolled::Failed => failures += 1,
      }
   }
   STATE.with_borrow_mut(|state| state.queueing = false);
   log(&format!("queue all started {started} quests, {accepted} just accepted"));
   toast(&logic::manual_summary(started, accepted));
   refresh_button();
}

/// One row of the quest menu.
#[derive(Clone, Copy)]
enum Act {
   Show,
   MarkIgnored,
   ResetIgnored,
   QueueAll,
   ClearQueue,
   PauseEnroll,
   PauseComplete,
   Fetch,
   Types,
   Page,
   Settings,
}

/// The original's right-click menu on the quest button.
async fn menu() {
   let options = Options::load();
   let (count, queued, busy, blocked) = STATE.with_borrow(|state| {
      (
         state.count,
         state.queue.len(),
         state.queueing || state.draining,
         state.blocked > now(),
      )
   });
   let mut rows: Vec<(String, bool, Act)> = vec![("Show Quests".to_owned(), false, Act::Show)];
   if count > 0 {
      rows.push(("Mark All Ignored".to_owned(), false, Act::MarkIgnored));
   }
   if !options.ignored.trim().is_empty() {
      rows.push(("Reset Ignored List".to_owned(), true, Act::ResetIgnored));
   }
   let suffix = if blocked {
      " (Rate-Limited)"
   } else if busy {
      " (In-Progress)"
   } else {
      ""
   };
   rows.push((format!("Queue All Quests{suffix}"), false, Act::QueueAll));
   if queued > 0 {
      rows.push(("Clear Quest Queue".to_owned(), true, Act::ClearQueue));
   }
   if options.enroll {
      let verb = if options.pause_enroll { "Unpause" } else { "Pause" };
      rows.push((format!("{verb} Auto-Enrollment"), false, Act::PauseEnroll));
   }
   if options.all_accepted {
      let verb = if options.pause_complete { "Unpause" } else { "Pause" };
      rows.push((format!("{verb} Auto-Processing"), false, Act::PauseComplete));
   }
   rows.push(("Fetch Quests".to_owned(), false, Act::Fetch));
   rows.push(("Choose Counted Types".to_owned(), false, Act::Types));
   rows.push(("Open Quests Page".to_owned(), false, Act::Page));
   rows.push(("Plugin Settings".to_owned(), false, Act::Settings));
   let choices = rows
      .iter()
      .map(|(label, danger, _)| MenuRow {
         label:  label.clone(),
         icon:   None,
         danger: *danger,
      })
      .collect::<Vec<_>>();
   let Some(picked) = choose(None, None, choices).await else {
      return;
   };
   let Some(&(_, _, act)) = usize::try_from(picked).ok().and_then(|at| rows.get(at)) else {
      return;
   };
   match act {
      Act::Show => show_quests().await,
      Act::MarkIgnored => mark_all_ignored().await,
      Act::ResetIgnored => {
         save_setting("ignoredQuestIDs", SettingValue::Text(String::new()));
         restart_poll();
      },
      Act::QueueAll => {
         if !busy {
            complete_all_manual().await;
         }
      },
      Act::ClearQueue => {
         STATE.with_borrow_mut(|state| {
            let queued = state.queue.drain(..).collect::<Vec<_>>();
            for id in queued {
               state.active.remove(&id);
            }
         });
         refresh_button();
         refresh_dialog();
      },
      Act::PauseEnroll => {
         save_setting("pauseAccepting", SettingValue::Switch(!options.pause_enroll));
         restart_poll();
      },
      Act::PauseComplete => {
         save_setting("pauseCompleting", SettingValue::Switch(!options.pause_complete));
         restart_poll();
      },
      Act::Fetch => restart_poll(),
      Act::Types => open_types(),
      Act::Page => open_quest_page(),
      Act::Settings => {
         let _ = open_sunbird_settings(Some("hc-quest-completer"));
      },
   }
}

fn save_setting(key: &str, value: SettingValue) {
   if !settings::set(key, &value) {
      log(&format!("couldn't save setting {key}"));
   }
}

/// The original's Mark All Ignored: every unclaimed quest the button counts
/// joins the ignored list.
async fn mark_all_ignored() {
   let options = Options::load();
   let list = quests().await;
   let mut ids = logic::listed_ids(&options.ignored);
   for quest in &list {
      let Some(id) = quest_id(quest) else {
         continue;
      };
      let counts = !claimed(quest)
         && !expired(quest)
         && field(quest, &["config"]).is_some_and(|config| counted(&options, &config));
      if counts && !ids.contains(&id) {
         ids.push(id);
      }
   }
   let joined = ids
      .iter()
      .map(u64::to_string)
      .collect::<Vec<_>>()
      .join(", ");
   save_setting("ignoredQuestIDs", SettingValue::Text(joined));
   restart_poll();
}

// --- the quests dialog and the type picker
// --------------------------------------------------

fn words(value: &str, style: TextStyle) -> Component {
   Component::Text(Text {
      value: value.to_owned(),
      style,
      color: None,
   })
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack {
      gap,
      align,
      wrap: false,
   }
}

fn row_button(label: &str, disabled: bool) -> Component {
   Component::Button(Button {
      label: label.to_owned(),
      icon: None,
      style: ButtonStyle::Secondary,
      active: false,
      disabled,
   })
}

/// A passive node: text and containers never send events.
fn plain(component: &Component) -> Result<Node, UiError> {
   Node::create(Hook::Dialog.into(), component)
}

fn footer() -> Result<Node, UiError> {
   let footer = plain(&Component::Row(stack(Space::Sm, Align::End)))?;
   let done = Node::create(
      Hook::Close.into(),
      &Component::Button(Button {
         label:    "Done".to_owned(),
         icon:     None,
         style:    ButtonStyle::Primary,
         active:   false,
         disabled: false,
      }),
   )?;
   footer.insert(&done, None);
   Ok(footer)
}

fn stage_of(state: &State, row: &Row) -> Stage {
   if state.active.contains(&row.id) && !state.stopping.contains(&row.id) {
      match state.queue.iter().position(|&queued| queued == row.id) {
         Some(at) => Stage::Queued(at + 1),
         None => Stage::Running,
      }
   } else if state.resuming.contains(&row.id) {
      Stage::Resuming
   } else if row.enrolled.is_some() {
      Stage::Accepted
   } else {
      Stage::NotAccepted
   }
}

/// Seconds done: the live count while running, else what Discord stored, or
/// the time since accepting for quicker videos.
fn progress_of(state: &State, row: &Row) -> f64 {
   if let Some(&live) = state.progress.get(&row.id) {
      return live;
   }
   match row.enrolled {
      Some(at) if row.quick => seconds_since(at).max(row.stored),
      _ => row.stored,
   }
}

/// What one row shows: the line under the name, the bar, the button and
/// whether the button works.
fn row_view(state: &State, row: &Row) -> (String, f32, String, bool) {
   let Some(task) = &row.task else {
      let status = if row.completed { "Completed" } else { "Not supported" };
      return (
         logic::reward_line(status, row.orbs, row.reward.as_deref()),
         if row.completed { 1.0 } else { 0.0 },
         status.to_owned(),
         true,
      );
   };
   if row.completed {
      return (
         logic::reward_line("Completed", row.orbs, row.reward.as_deref()),
         1.0,
         "Completed".to_owned(),
         true,
      );
   }
   let stage = stage_of(state, row);
   let progress = progress_of(state, row);
   let achievement = task == "ACHIEVEMENT_IN_ACTIVITY";
   let button = logic::stage_label(stage, progress, row.target, achievement, false);
   let status = logic::stage_label(stage, progress, row.target, achievement, true);
   #[expect(clippy::cast_possible_truncation, reason = "a fraction from 0 to 1")]
   let filled = if row.target > 0.0 {
      (progress / row.target).clamp(0.0, 1.0) as f32
   } else {
      0.0
   };
   (
      logic::reward_line(&status, row.orbs, row.reward.as_deref()),
      filled,
      button,
      false,
   )
}

fn bar(filled: f32, name: &str) -> Progress {
   Progress {
      value: filled,
      label: format!("{name} progress"),
   }
}

/// Brings the open quests dialog up to date. Called when progress moves or a
/// quest starts or stops; nothing runs while the dialog is shut.
fn refresh_dialog() {
   STATE.with_borrow(|state| {
      let Some(open) = &state.open else {
         return;
      };
      for row in &open.rows {
         let (line, filled, label, disabled) = row_view(state, row);
         let _ = row.subtitle.update(&words(&line, TextStyle::Muted));
         if let Some(node) = &row.bar {
            let _ = node.update_progress(&bar(filled, &row.name));
         }
         let _ = row.button.update(&row_button(&label, disabled));
      }
   });
}

fn whole(value: f64) -> u64 {
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "a reward count, floored at 0"
   )]
   let whole = value.max(0.0) as u64;
   whole
}

/// The quest's orbs, or the name of its first reward.
fn reward_of(config: &Value) -> (Option<u64>, Option<String>) {
   let rewards = field(config, &["rewards_config", "rewards"])
      .map(|list| list.items())
      .unwrap_or_default();
   let orbs = rewards
      .iter()
      .find_map(|reward| number(reward, &["orb_quantity"]))
      .map(whole);
   let name = rewards.first().and_then(|reward| {
      text(reward, &["messages", "name_with_article"])
         .or_else(|| text(reward, &["messages", "name"]))
   });
   (orbs, name)
}

/// Builds the dialog rows for the quests not yet claimed or expired.
fn quest_rows(list: &[Value], options: &Options, root: &Node, keep: &mut Vec<Node>) -> Result<Vec<Row>, UiError> {
   let mut rows = Vec::new();
   for quest in sorted_by_expiry(list) {
      let Some(id) = quest_id(quest) else {
         continue;
      };
      if claimed(quest) || expired(quest) || rows.len() >= 100 {
         continue;
      }
      let own_config = field(quest, &["config"]);
      let config = own_config.as_ref().unwrap_or(quest);
      let plan = task_plan(quest, options);
      let quick = options.quicker
         && plan
            .as_ref()
            .is_some_and(|plan| logic::kind(&plan.task) == Some(Kind::Watch));
      let target = plan.as_ref().map_or(0.0, |plan| {
         if quick {
            (plan.target - logic::VIDEO_LEEWAY).max(0.0)
         } else {
            plan.target
         }
      });
      let (orbs, reward) = reward_of(config);
      let line = plain(&Component::Row(stack(Space::Md, Align::Center)))?;
      let info = plain(&Component::Column(stack(Space::Xs, Align::Stretch)))?;
      let name = plain(&words(&quest_name(config), TextStyle::Label))?;
      let subtitle = plain(&words("", TextStyle::Muted))?;
      info.insert(&name, None);
      info.insert(&subtitle, None);
      let bar_node = if plan.is_some() {
         match Node::create_progress(Hook::Dialog.into(), &bar(0.0, &quest_name(config))) {
            Ok(node) => {
               info.insert(&node, None);
               Some(node)
            },
            Err(_) => None,
         }
      } else {
         None
      };
      #[expect(clippy::cast_possible_truncation, reason = "at most 100 rows")]
      let button = Node::create(Hook::Row(rows.len() as u32).into(), &row_button("", true))?;
      line.insert(&info, None);
      line.insert(&button, None);
      root.insert(&line, None);
      keep.extend([line, info, name]);
      rows.push(Row {
         id,
         name: quest_name(config),
         stored: plan.as_ref().map_or(0.0, |plan| plan.progress),
         enrolled: time_at(quest, &["user_status", "enrolled_at"]),
         completed: text(quest, &["user_status", "completed_at"]).is_some(),
         task: plan.map(|plan| plan.task),
         target,
         quick,
         orbs,
         reward,
         subtitle,
         bar: bar_node,
         button,
      });
   }
   Ok(rows)
}

/// The original's quest tiles, as a dialog: each quest with its reward, its
/// progress and the Complete / Stop button.
async fn show_quests() {
   let options = Options::load();
   let list = quests().await;
   let built = (|| -> Result<Open, UiError> {
      let root = Node::create(
         Hook::Dialog.into(),
         &Component::Scroll(Scroll {
            max_height: Some(520),
            columns:    1,
         }),
      )?;
      let column = plain(&Component::Column(stack(Space::Md, Align::Stretch)))?;
      root.insert(&column, None);
      let mut keep = Vec::new();
      let rows = quest_rows(&list, &options, &column, &mut keep)?;
      if rows.is_empty() {
         let empty = plain(&words("No quests waiting.", TextStyle::Muted))?;
         column.insert(&empty, None);
         keep.push(empty);
      }
      let footer = footer()?;
      let waiting = rows.iter().filter(|row| !row.completed).count();
      let subtitle = match waiting {
         1 => "1 quest to finish".to_owned(),
         count => format!("{count} quests to finish"),
      };
      let dialog = open_dialog(
         &Dialog {
            title:    "Quests".to_owned(),
            subtitle: Some(subtitle),
            size:     DialogSize::Medium,
         },
         &root,
         Some(&footer),
      )?;
      keep.extend([root, column, footer]);
      Ok(Open {
         _dialog: dialog,
         _root: keep,
         rows,
         boxes: Vec::new(),
      })
   })();
   match built {
      Ok(open) => {
         STATE.with_borrow_mut(|state| state.open = Some(open));
         refresh_dialog();
      },
      Err(err) => log(&format!("couldn't show the quests: {}", err.name())),
   }
}

/// The key the type picker's box `at` stands for.
fn type_key(at: u32) -> Option<&'static str> {
   let at = usize::try_from(at).ok()?;
   match at.checked_sub(logic::REWARD_TYPES.len()) {
      None => logic::REWARD_TYPES.get(at).map(|(_, key, _)| *key),
      Some(task) => logic::TASK_TYPES.get(task).map(|(key, _)| *key),
   }
}

/// The original's included-types submenu, as a dialog of tick boxes.
fn open_types() {
   let included = Options::load().included;
   let built = (|| -> Result<Open, UiError> {
      let root = plain(&Component::Column(stack(Space::Sm, Align::Stretch)))?;
      let mut keep = Vec::new();
      let mut boxes = Vec::new();
      let groups: [(&str, Vec<(&str, &str)>); 2] = [
         (
            "Rewards",
            logic::REWARD_TYPES
               .iter()
               .map(|(_, key, label)| (*key, *label))
               .collect(),
         ),
         ("Tasks", logic::TASK_TYPES.to_vec()),
      ];
      for (heading, entries) in groups {
         let title = plain(&words(heading, TextStyle::Label))?;
         root.insert(&title, None);
         keep.push(title);
         for (key, label) in entries {
            #[expect(clippy::cast_possible_truncation, reason = "15 boxes")]
            let tag = Hook::Type(boxes.len() as u32);
            let tick = Node::create_checkbox(tag.into(), &Checkbox {
               label:   label.to_owned(),
               checked: logic::type_on(&included, key),
            })?;
            root.insert(&tick, None);
            boxes.push(tick);
         }
      }
      let footer = footer()?;
      let dialog = open_dialog(
         &Dialog {
            title:    "Counted quest types".to_owned(),
            subtitle: Some(
               "A quest counts when one of its rewards and one of its tasks are ticked. The \
                button counts these, new-quest notices name them and auto-accept takes them."
                  .to_owned(),
            ),
            size:     DialogSize::Small,
         },
         &root,
         Some(&footer),
      )?;
      keep.extend([root, footer]);
      Ok(Open {
         _dialog: dialog,
         _root: keep,
         rows: Vec::new(),
         boxes,
      })
   })();
   match built {
      Ok(open) => STATE.with_borrow_mut(|state| state.open = Some(open)),
      Err(err) => log(&format!("couldn't show the quest types: {}", err.name())),
   }
}

fn toggle_type(at: u32, on: bool) {
   let Some(key) = type_key(at) else {
      return;
   };
   let next = logic::set_type(&Options::load().included, key, on);
   save_setting("questButtonIncludedTypes", SettingValue::Text(next));
   STATE.with_borrow(|state| {
      if let Some(tick) = state
         .open
         .as_ref()
         .and_then(|open| open.boxes.get(usize::try_from(at).ok()?))
      {
         let label = logic::REWARD_TYPES
            .iter()
            .map(|(_, key, label)| (*key, *label))
            .chain(logic::TASK_TYPES.iter().copied())
            .find(|(have, _)| *have == key)
            .map_or(key, |(_, label)| label);
         let _ = tick.update_checkbox(&Checkbox {
            label:   label.to_owned(),
            checked: on,
         });
      }
   });
}

fn close_open() {
   let open = STATE.with_borrow_mut(|state| state.open.take());
   let types = open.as_ref().is_some_and(|open| !open.boxes.is_empty());
   drop(open);
   if types {
      // The counted types changed, so count again.
      restart_poll();
   }
}

async fn press_row(at: u32) {
   let picked = STATE.with_borrow(|state| {
      let row = state.open.as_ref()?.rows.get(usize::try_from(at).ok()?)?;
      let works = row.task.is_some() && !row.completed;
      works.then(|| (row.id, row.name.clone(), stage_of(state, row)))
   });
   let Some((id, name, stage)) = picked else {
      return;
   };
   match stage {
      Stage::Running | Stage::Queued(_) => stop(id),
      Stage::Resuming | Stage::Accepted => start_with(id, true),
      Stage::NotAccepted => {
         if enroll(id, &name).await == Enrolled::Yes {
            STATE.with_borrow_mut(|state| {
               if let Some(row) = state
                  .open
                  .as_mut()
                  .and_then(|open| open.rows.iter_mut().find(|row| row.id == id))
               {
                  row.enrolled = Some(now());
               }
            });
            start_with(id, true);
         }
      },
   }
   refresh_dialog();
}

// --- new quests
// ----------------------------------------------------------------------------

fn ids_of(list: &[Value]) -> Vec<u64> {
   list.iter().filter_map(quest_id).collect()
}

/// Counts the quests for the button, and tells about new quests: the ones in
/// the list and, when asked, the ones Discord leaves out of it.
async fn look(page: &Value) {
   let options = Options::load();
   let list = quests_of(Some(page));
   warn_if_hidden(&options, &list);
   let counts = |quest: &Value| {
      quest_id(quest).is_some_and(|id| !logic::skipped(&options.ignored, id))
         && !claimed(quest)
         && !expired(quest)
         && field(quest, &["config"]).is_some_and(|config| counted(&options, &config))
   };
   let count = list.iter().filter(|quest| counts(quest)).count();
   STATE.with_borrow_mut(|state| state.count = count);
   refresh_button();
   if !list.is_empty() {
      let known = key("seen").and_then(|key| storage::get(&key));
      let first = known.is_none();
      let known = known.map(|text| logic::id_list(&text)).unwrap_or_default();
      let fresh = list
         .iter()
         .filter(|quest| counts(quest) && quest_id(quest).is_some_and(|id| !known.contains(&id)))
         .collect::<Vec<_>>();
      save_ids("seen", &ids_of(&list));
      if let Some(quest) = fresh.first().filter(|_| !first) {
         let name = field(quest, &["config"]).map_or_else(|| "A quest".to_owned(), |config| quest_name(&config));
         let id = quest_id(quest).unwrap_or_default();
         log(&format!("{} new quests", fresh.len()));
         if logic::notice(options.mute, options.new_banner) {
            let (title, body) = logic::new_quest_text(fresh.len(), &name, id, false);
            notify(&title, Some(&body), false);
         }
         ring(options.mute, options.new_sound, options.new_volume);
      }
   }
   if options.excluded_banner || options.excluded_sound != Sound::None {
      look_excluded(page, &options).await;
   }
}

/// Looks up quests Discord left out of the list, one a second and at most ten
/// a check, as the original does.
async fn look_excluded(page: &Value, options: &Options) {
   let ids = field(page, &["excluded_quests"])
      .map(|list| list.items())
      .unwrap_or_default()
      .iter()
      .filter_map(quest_id)
      .collect::<Vec<_>>();
   let known = key("seenx").and_then(|key| storage::get(&key));
   let first = known.is_none();
   let known = known.map(|text| logic::id_list(&text)).unwrap_or_default();
   save_ids("seenx", &ids);
   if first {
      return;
   }
   let mut fresh = Vec::new();
   for &id in ids.iter().filter(|id| !known.contains(id)).take(10) {
      sleep(1000).await;
      let config = match get(format!("/quests/{id}")).await {
         Ok(response) if (200..300).contains(&response.status) => Value::parse(&response.body),
         _ => None,
      };
      let Some(config) = config else {
         continue;
      };
      if counted(options, &config) && !logic::skipped(&options.ignored, id) {
         fresh.push((id, quest_name(&config)));
      }
   }
   let Some((id, name)) = fresh.first() else {
      return;
   };
   log(&format!(
      "new excluded quests: {}",
      fresh
         .iter()
         .map(|(id, name)| format!("{name} ({id})"))
         .collect::<Vec<_>>()
         .join(", ")
   ));
   if logic::notice(options.mute, options.excluded_banner) {
      let (title, body) = logic::new_quest_text(fresh.len(), name, *id, true);
      notify(&title, Some(&body), false);
   }
   ring(options.mute, options.excluded_sound, options.excluded_volume);
}

// --- the check loop
// ------------------------------------------------------------------------

/// The original's processing pass: for each quest, soonest to expire first,
/// accept it and finish it as the settings say. Accepting waits a second each
/// time and stops for the round on a rate limit or after three failures.
async fn process_all(list: &[Value], first_round: bool) {
   let options = Options::load();
   let stopped = load_ids("stopped");
   let resume = first_round && options.resume && resume_fresh();
   let running = if resume { load_ids("running") } else { Vec::new() };
   let mut failures = 0;
   let mut limited = false;
   for quest in sorted_by_expiry(list) {
      let Some(id) = quest_id(quest) else {
         continue;
      };
      if claimed(quest)
         || text(quest, &["user_status", "completed_at"]).is_some()
         || expired(quest)
         || not_started(quest)
      {
         continue;
      }
      let enrolled = text(quest, &["user_status", "enrolled_at"]).is_some();
      let finishable = task_plan(quest, &options).is_some();
      let ignored = logic::skipped(&options.ignored, id);
      let is_stopped = stopped.contains(&id);
      let (failed, active) =
         STATE.with_borrow(|state| (state.failed.contains(&id), state.active.contains(&id)));
      let (accept, finish) = logic::process(Process {
         manual: false,
         enrolled,
         finishable,
         counted: field(quest, &["config"]).is_some_and(|config| counted(&options, &config)),
         ignored,
         running: active,
         stopped: is_stopped,
         all_accepted: options.all_accepted,
         pause_complete: options.pause_complete,
         auto_enroll: options.enroll,
         pause_enroll: options.pause_enroll,
      });
      let resumed =
         resume && enrolled && finishable && !ignored && !is_stopped && running.contains(&id);
      if accept {
         if limited || failed || failures >= logic::MAX_ENROLL_FAILURES {
            continue;
         }
         sleep(1000).await;
         let name = field(quest, &["config"]).map_or_else(|| "A quest".to_owned(), |config| quest_name(&config));
         match enroll(id, &name).await {
            Enrolled::Yes => start_with(id, false),
            Enrolled::Limited => limited = true,
            Enrolled::Failed => {
               failures += 1;
               STATE.with_borrow_mut(|state| {
                  state.failed.insert(id);
               });
            },
         }
      } else if (finish || resumed) && enrolled && !active {
         start_with(id, false);
      }
   }
}

async fn poll(round: u64) {
   let mut first = true;
   while polling(round) {
      if first && Options::load().resume && resume_fresh() {
         let running = load_ids("running");
         STATE.with_borrow_mut(|state| state.resuming = running.into_iter().collect());
         refresh_dialog();
      }
      let page = quest_page().await;
      if !polling(round) {
         return;
      }
      if let Some(ref page) = page {
         let list = quests_of(Some(page));
         look(page).await;
         process_all(&list, first).await;
         if first {
            let options = Options::load();
            for quest in &list {
               claim_if_done(&options, quest).await;
            }
         }
      }
      if first {
         first = false;
         STATE.with_borrow_mut(|state| state.resuming.clear());
         refresh_dialog();
      }
      let wait = if page.is_some() {
         logic::fetch_seconds(Options::load().interval).saturating_mul(1000)
      } else {
         10_000
      };
      sleep(wait).await;
   }
}

/// Starts the quest check loop again. Running quests carry on.
fn restart_poll() {
   let round = STATE.with_borrow_mut(|state| {
      state.poll += 1;
      state.poll
   });
   defer(Hook::Poll.into(), round);
}

struct QuestCompleter;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   tags: Hook,
   grants: [discord_read, discord_write],
   enabled: false,
   warning: "Finishes Discord quests for you. Discord's rules forbid this and can take rewards away or ban the account",
   description: "Finishes the quests you accept: videos, PC, console and activity play quests",
   version: "0.6.1",
   author: "HaloCord (from TestCord's Questify)",
)]
impl Plugin for QuestCompleter {
   async fn init() -> Result<(), String> {
      let enroll = observe(Hook::Enroll.into(), &Route {
         method:   Some(Method::Post),
         endpoint: Endpoint::Path(Pattern {
            prefix: "/quests/".to_owned(),
            suffix: Some("/enroll".to_owned()),
         }),
      });
      let list = observe(Hook::List.into(), &Route {
         method:   Some(Method::Get),
         endpoint: Endpoint::Path(Pattern {
            prefix: "/quests/@me".to_owned(),
            suffix: Some("/@me".to_owned()),
         }),
      });
      STATE.with_borrow_mut(|state| {
         state._hooks = vec![enroll, list];
         state.generation = now();
      });
      restart_poll();
      refresh_button();
      Ok(())
   }

   async fn deferred(tag: Hook, id: u64) {
      let generation = STATE.with_borrow(|state| state.generation);
      match tag {
         Hook::Poll => poll(id).await,
         Hook::Queue => drain(id).await,
         Hook::Run => run(id, generation).await,
         _ => {},
      }
   }

   async fn discord_response(tag: Hook, request: Request, status: u16, body: &Body) {
      if !(200..300).contains(&status) {
         return;
      }
      match tag {
         Hook::Enroll => {
            if let Some(id) = logic::quest_in_path(&request.path)
               && !logic::skipped(&Options::load().ignored, id)
            {
               log(&format!("you accepted quest {id}"));
               remember("stopped", id, false);
               start_with(id, false);
            }
         },
         Hook::List => {
            if let Some(page) = body.json() {
               look(&page).await;
            }
         },
         _ => {},
      }
   }

   async fn ui_event(tag: Hook, event: UiEvent, _place: Place) {
      match (tag, event) {
         (Hook::Button, UiEvent::Press) => press_button().await,
         (Hook::Close, UiEvent::Press) | (Hook::Dialog, UiEvent::Dismissed) => close_open(),
         (Hook::Row(at), UiEvent::Press) => press_row(at).await,
         (Hook::Type(at), UiEvent::Toggled(on)) => toggle_type(at, on),
         _ => {},
      }
   }

   async fn account_switched(_user: u64) {
      STATE.with_borrow_mut(|state| {
         state.generation = now();
         state.active.clear();
         state.queue.clear();
         state.draining = false;
         state.stopping.clear();
         state.progress.clear();
         state.failed.clear();
         state.count = 0;
      });
      refresh_button();
      restart_poll();
   }

   async fn setting_changed(key: OptionsKey, _options: Options) {
      match key {
         OptionsKey::Interval
         | OptionsKey::AllAccepted
         | OptionsKey::Enroll
         | OptionsKey::PauseComplete
         | OptionsKey::PauseEnroll
         | OptionsKey::Included
         | OptionsKey::Ignored => restart_poll(),
         OptionsKey::QuestButtonDisplay | OptionsKey::QuestButtonIndicator => refresh_button(),
         _ => {},
      }
   }
}
