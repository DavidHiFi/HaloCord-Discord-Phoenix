//! Quest Completer: finishes Discord quests for you once you accept them. Video
//! quests report their watch progress the way the player does, and play quests
//! send the same heartbeats a running game would. Ported from TestCord's
//! Questify auto-complete.

mod logic;

use std::{
   cell::RefCell,
   collections::{
      BTreeSet,
      VecDeque,
   },
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use logic::{
   Kind,
   Rng,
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
   storage,
   types::Place,
   ui::{
      Button,
      ButtonStyle,
      Component,
      Icon,
      Mounted,
      Node,
      mount,
      notify,
      open_sunbird_settings,
      open_url,
      play_sound,
      toast,
   },
};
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

/// What pressing the server-list button does, as the original's left click.
#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum ButtonAction {
   #[choice(value = "open-quests", label = "Open Quests")]
   OpenQuests,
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
      description = "Carry on with quests that were still running when Discord closed",
      default = true
   )]
   resume:       bool,
   #[setting(
      key = "autoCompleteQuests",
      title = "Finish every accepted quest",
      description = "Also finish quests you accepted before, not only the ones you accept from \
                     now on",
      default = false
   )]
   all_accepted: bool,
   #[setting(
      key = "autoEnrollQuests",
      title = "Accept new quests for me",
      description = "Accepts each new quest Discord offers that this plugin can finish",
      default = false
   )]
   enroll:       bool,
   #[setting(
      key = "questFetchInterval",
      title = "Check for quests every (seconds)",
      description = "How often to look for new quests. At least 300",
      default = 1800.0
   )]
   interval:     f64,
   #[setting(
      key = "notifyOnNewQuests",
      title = "Sound for new quests",
      description = "Plays a sound when a new quest shows up",
      default = true
   )]
   new_sound_on: bool,
   #[setting(
      key = "newQuestBanner",
      title = "Banner for new quests",
      description = "Also shows a banner. Sunbird's own Questify shows one already, so this \
                     starts off",
      default = false
   )]
   new_banner:   bool,
   #[setting(
      key = "newQuestAlertSound",
      title = "New quest sound",
      description = "Sound played when a new quest shows up",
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
      key = "notifyOnQuestComplete",
      title = "Tell me when a quest is done",
      description = "Shows a banner and plays a sound when a quest is ready to claim",
      default = true
   )]
   done_notify:  bool,
   #[setting(
      key = "questCompletedAlertSound",
      title = "Quest done sound",
      description = "Sound played when a quest is ready to claim",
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
      description = "Quest ids this plugin never finishes or accepts, separated by commas",
      default = ""
   )]
   ignored:      String,
   #[setting(
      key = "pauseCompleting",
      title = "Pause finishing quests",
      description = "Stops starting new quests. Quests already running carry on",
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
      description = "Silences every banner and sound from this plugin",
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
      description = "Shows the quest button under Home in the server list, with how many quests \
                     are running or waiting",
      default = ButtonDisplay::Always
   )]
   quest_button_display: ButtonDisplay,
   #[setting(
      key = "questButtonLeftClickAction",
      title = "Quest button click",
      description = "What pressing the quest button does. Queue All Quests accepts and finishes \
                     every quest it can",
      default = ButtonAction::OpenQuests
   )]
   quest_button_left_click_action: ButtonAction,
}

impl Options {
   fn allows(&self, task: &str) -> bool {
      match task {
         "WATCH_VIDEO" => self.video,
         "WATCH_VIDEO_ON_MOBILE" => self.mobile_video,
         "PLAY_ON_DESKTOP" => self.desktop,
         "PLAY_ON_XBOX" => self.xbox,
         "PLAY_ON_PLAYSTATION" => self.playstation,
         "PLAY_ACTIVITY" => self.activity,
         "ACHIEVEMENT_IN_ACTIVITY" => self.achievement,
         _ => false,
      }
   }
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Enroll,
   List,
   Poll,
   Run,
   Queue,
   Button,
}

#[derive(Default)]
struct State {
   generation: u64,
   poll:       u64,
   active:     BTreeSet<u64>,
   queue:      VecDeque<u64>,
   draining:   bool,
   _hooks:     Vec<Interceptor>,
   waiting:    usize,
   drawn:      Option<String>,
   button:     Option<(Node, Mounted)>,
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

fn current(generation: u64) -> bool {
   STATE.with_borrow(|state| state.generation == generation)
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

fn ring(sound: Sound, percent: f64) {
   if let Some(tone) = sound.tone() {
      let _ = play_sound(Some(&logic::wav(tone)), volume(percent));
   }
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

fn remember_running(id: u64, running: bool) {
   remember("running", id, running);
}

// --- talking to Discord
// --------------------------------------------------------------------

async fn quests() -> Vec<Value> {
   match get("/quests/@me".to_owned()).await {
      Ok(response) if (200..300).contains(&response.status) => {
         Value::parse(&response.body)
            .and_then(|json| json.get("quests"))
            .map(|list| list.items())
            .unwrap_or_default()
      },
      Ok(response) => {
         log(&format!("quest list refused (HTTP {})", response.status));
         Vec::new()
      },
      Err(err) => {
         log(&format!("quest list failed: {}", err.name()));
         Vec::new()
      },
   }
}

async fn quest(id: u64) -> Option<Value> {
   let wanted = id.to_string();
   quests()
      .await
      .into_iter()
      .find(|quest| text(quest, &["id"]).as_deref() == Some(wanted.as_str()))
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

// --- claiming rewards
// ---------------------------------------------------------------------

/// Claims a finished quest's reward once, when the setting is on. Discord can
/// answer with a captcha demand, so a failure is only logged.
async fn claim_if_done(options: &Options, quest: &Value) {
   if !options.claim {
      return;
   }
   let Some(id) = text(quest, &["id"]).and_then(|id| id.parse::<u64>().ok()) else {
      return;
   };
   let done = text(quest, &["user_status", "completed_at"]).is_some();
   let claimed = text(quest, &["user_status", "claimed_at"]).is_some();
   let tried = load_ids("claiming").contains(&id);
   if !logic::should_claim(true, done, claimed, tried) {
      return;
   }
   remember("claiming", id, true);
   let name = text(quest, &["config", "messages", "quest_name"])
      .unwrap_or_else(|| "A quest".to_owned());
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
      let id = text(quest, &["id"])?.parse::<u64>().ok()?;
      let done = text(quest, &["user_status", "completed_at"]).is_some()
         || text(quest, &["user_status", "claimed_at"]).is_some()
         || text(quest, &["config", "expires_at"])
            .and_then(|at| logic::parse_time(&at))
            .is_some_and(|expires| expires <= now());
      Some((id, done))
   }));
   let (warn, next) = logic::hidden_warning(&stored, now(), list.len(), &worrying);
   let _ = storage::set(&key, &next);
   let listed = list
      .iter()
      .filter_map(|quest| text(quest, &["id"]).and_then(|id| id.parse::<u64>().ok()))
      .collect::<Vec<_>>();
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

fn plan(quest: &Value, options: &Options) -> Option<Plan> {
   if let Some(id) = text(quest, &["id"]).and_then(|id| id.parse::<u64>().ok())
      && logic::skipped(&options.ignored, id)
   {
      return None;
   }
   if text(quest, &["user_status", "completed_at"]).is_some() {
      return None;
   }
   if text(quest, &["config", "expires_at"])
      .and_then(|at| logic::parse_time(&at))
      .is_some_and(|expires| expires <= now())
   {
      return None;
   }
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
      name: text(quest, &["config", "messages", "quest_name"])
         .unwrap_or_else(|| "A quest".to_owned()),
      target: number(&detail, &["target"])?,
      app: field(&detail, &["applications"])
         .and_then(|apps| apps.items().into_iter().next())
         .and_then(|app| text(&app, &["id"]))
         .or_else(|| text(quest, &["config", "application", "id"])),
      enrolled: text(quest, &["user_status", "enrolled_at"]).and_then(|at| logic::parse_time(&at)),
      progress: number(quest, &["user_status", "progress", task.as_str(), "value"]).unwrap_or(0.0),
      task,
   })
}

// --- running one quest
// ---------------------------------------------------------------------

async fn run_video(id: u64, plan: &Plan, generation: u64) -> bool {
   let options = Options::load();
   #[expect(
      clippy::cast_precision_loss,
      reason = "milliseconds since accepting fit easily"
   )]
   let elapsed = plan
      .enrolled
      .map_or(0.0, |at| now().saturating_sub(at) as f64 / 1000.0);
   let mut video = Video::new(plan.target, options.quicker, elapsed, plan.progress);
   let mut rng = Rng::new(now() ^ id);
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
      sleep(1000).await;
      if !current(generation) {
         return false;
      }
      if let Some(at) = video.tick(1.0, &mut rng) {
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
   loop {
      let Some(status) = post(id, "heartbeat", heartbeat_body(plan, false)).await else {
         return false;
      };
      let progress = number(&status, &["progress", plan.task.as_str(), "value"]).unwrap_or(0.0);
      if completed(&status) || progress >= plan.target {
         let _ = post(id, "heartbeat", heartbeat_body(plan, true)).await;
         return true;
      }
      let wait = logic::heartbeat_wait_ms(progress, plan.target);
      sleep(u32::try_from(wait).unwrap_or(60_000)).await;
      if !current(generation) {
         return false;
      }
   }
}

async fn complete(id: u64, generation: u64) {
   let options = Options::load();
   let Some(entry) = quest(id).await else {
      return;
   };
   let Some(plan) = plan(&entry, &options) else {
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
   if done {
      log(&format!("finished {}", plan.name));
      let options = Options::load();
      if logic::notice(options.mute, options.done_notify) {
         notify(
            "Quest complete",
            Some(&format!("{} is ready to claim", plan.name)),
            false,
         );
         ring(options.done_sound, options.done_volume);
      }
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
   });
   refresh_button();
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

fn start(id: u64) {
   let options = Options::load();
   if options.pause_complete {
      return;
   }
   let together = options.together;
   let (generation, first) = STATE.with_borrow_mut(|state| {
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
}

/// The quest glyph the original button wore, as drawn in the server list.
const QUEST_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path fill="currentColor" d="M7.5 21.7a8.95 8.95 0 0 1 9 0 1 1 0 0 0 1-1.73c-.6-.35-1.24-.64-1.9-.87.54-.3 1.05-.65 1.52-1.07a3.98 3.98 0 0 0 5.49-1.8.77.77 0 0 0-.24-.95 3.98 3.98 0 0 0-2.02-.76A4 4 0 0 0 23 10.47a.76.76 0 0 0-.71-.71 4.06 4.06 0 0 0-1.6.22 3.99 3.99 0 0 0 .54-5.35.77.77 0 0 0-.95-.24c-.75.36-1.37.95-1.77 1.67V6a4 4 0 0 0-4.9-3.9.77.77 0 0 0-.6.72 4 4 0 0 0 3.7 4.17c.89 1.3 1.3 2.95 1.3 4.51 0 3.66-2.75 6.5-6 6.5s-6-2.84-6-6.5c0-1.56.41-3.21 1.3-4.51A4 4 0 0 0 11 2.82a.77.77 0 0 0-.6-.72 4.01 4.01 0 0 0-4.9 3.96A4.02 4.02 0 0 0 3.73 4.4a.77.77 0 0 0-.95.24 3.98 3.98 0 0 0 .55 5.35 4 4 0 0 0-1.6-.22.76.76 0 0 0-.72.71l-.01.28a4 4 0 0 0 2.65 3.77c-.75.06-1.45.33-2.02.76-.3.22-.4.62-.24.95a4 4 0 0 0 5.49 1.8c.47.42.98.78 1.53 1.07-.67.23-1.3.52-1.91.87a1 1 0 1 0 1 1.73Z"/></svg>"#;

fn quest_button(label: &str) -> Component {
   Component::Button(Button {
      label: label.to_owned(),
      icon: Some(Icon::Svg(QUEST_SVG.to_owned())),
      style: ButtonStyle::Secondary,
      active: false,
      disabled: false,
   })
}

/// Mounts, updates or removes the quest button under Home in the server list.
fn refresh_button() {
   let display = Options::load().quest_button_display;
   let (running, waiting) = STATE.with_borrow(|state| (state.active.len(), state.waiting));
   let label = match display {
      ButtonDisplay::Never => None,
      ButtonDisplay::Always => Some(logic::button_label(running, waiting)),
      ButtonDisplay::Unclaimed => {
         (running > 0 || waiting > 0).then(|| logic::button_label(running, waiting))
      },
   };
   STATE.with_borrow_mut(|state| {
      if state.drawn == label && state.button.is_some() == label.is_some() {
         return;
      }
      state.drawn.clone_from(&label);
      let Some(label) = label else {
         state.button = None;
         return;
      };
      let component = quest_button(&label);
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

/// Pressing the server-list button: accepts and finishes every quest this
/// plugin can finish right now, including ones accepted before it started.
async fn complete_all_manual() {
   let options = Options::load();
   if options.pause_complete {
      toast("Quest Completer: finishing is paused in this plugin's settings");
      return;
   }
   let list = quests().await;
   let active = STATE.with_borrow(|state| state.active.clone());
   let mut rows = Vec::new();
   for quest in &list {
      let Some(id) = text(quest, &["id"]).and_then(|id| id.parse::<u64>().ok()) else {
         continue;
      };
      if active.contains(&id) {
         continue;
      }
      let enrolled = text(quest, &["user_status", "enrolled_at"]).is_some();
      rows.push((id, enrolled, plan(quest, &options).is_some()));
   }
   let mut started = 0;
   let mut accepted = 0;
   for (id, enrolled) in logic::manual_starts(&rows) {
      if enrolled {
         start(id);
         started += 1;
         continue;
      }
      let body = "{\"location\":11,\"is_targeted\":false,\"metadata_raw\":null}".to_owned();
      if post(id, "enroll", body).await.is_some() {
         accepted += 1;
         start(id);
         started += 1;
      }
   }
   log(&format!("button press started {started} quests, {accepted} just accepted"));
   toast(&logic::manual_summary(started, accepted));
   refresh_button();
}

// --- new quests
// ----------------------------------------------------------------------------

/// Plays the new-quest sound for quests not seen before, accepting them when
/// asked to.
async fn look(list: &[Value]) {
   let options = Options::load();
   warn_if_hidden(&options, list);
   let active = STATE.with_borrow(|state| state.active.clone());
   let waiting = list
      .iter()
      .filter(|quest| plan(quest, &options).is_some())
      .filter_map(|quest| text(quest, &["id"])?.parse::<u64>().ok())
      .filter(|id| !active.contains(id))
      .count();
   STATE.with_borrow_mut(|state| state.waiting = waiting);
   refresh_button();
   if list.is_empty() {
      return;
   }
   let known = key("seen").and_then(|key| storage::get(&key));
   let first = known.is_none();
   let known = known.map(|text| logic::id_list(&text)).unwrap_or_default();
   let mut seen = Vec::new();
   let mut fresh = Vec::new();
   for quest in list {
      let Some(id) = text(quest, &["id"]).and_then(|id| id.parse::<u64>().ok()) else {
         continue;
      };
      seen.push(id);
      if !known.contains(&id)
         && !logic::skipped(&options.ignored, id)
         && text(quest, &["user_status", "claimed_at"]).is_none()
      {
         fresh.push((
            id,
            text(quest, &["config", "messages", "quest_name"])
               .unwrap_or_else(|| "A quest".to_owned()),
         ));
      }
   }
   save_ids("seen", &seen);
   if first || fresh.is_empty() {
      return;
   }
   if logic::notice(options.mute, options.new_sound_on) {
      ring(options.new_sound, options.new_volume);
   }
   if logic::notice(options.mute, options.new_banner) {
      let names = fresh
         .iter()
         .map(|(_, name)| name.as_str())
         .collect::<Vec<_>>()
         .join(", ");
      let title = if fresh.len() == 1 {
         "New quest".to_owned()
      } else {
         format!("{} new quests", fresh.len())
      };
      notify(&title, Some(&names), false);
   }
   if !options.enroll || options.pause_enroll {
      return;
   }
   for (id, _) in fresh {
      let Some(quest) = list
         .iter()
         .find(|quest| text(quest, &["id"]).as_deref() == Some(id.to_string().as_str()))
      else {
         continue;
      };
      if text(quest, &["user_status", "enrolled_at"]).is_some() || plan(quest, &options).is_none() {
         continue;
      }
      let body = "{\"location\":11,\"is_targeted\":false,\"metadata_raw\":null}".to_owned();
      if post(id, "enroll", body).await.is_some() {
         start(id);
      }
   }
}

async fn poll(round: u64) {
   let mut first = true;
   while polling(round) {
      let list = quests().await;
      if !polling(round) {
         return;
      }
      if first {
         first = false;
         let options = Options::load();
         let running = load_ids("running");
         for quest in &list {
            let Some(id) = text(quest, &["id"]).and_then(|id| id.parse::<u64>().ok()) else {
               continue;
            };
            let accepted = text(quest, &["user_status", "enrolled_at"]).is_some();
            if accepted
               && !logic::skipped(&options.ignored, id)
               && (options.all_accepted || (options.resume && running.contains(&id)))
            {
               start(id);
            }
            claim_if_done(&options, quest).await;
         }
      }
      look(&list).await;
      let every = Options::load().interval.max(300.0);
      #[expect(
         clippy::cast_possible_truncation,
         clippy::cast_sign_loss,
         reason = "at least 300 seconds, capped at a day"
      )]
      let wait = (every.min(86_400.0) * 1000.0) as u32;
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
   version: "0.3.2",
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
         Hook::Enroll | Hook::List | Hook::Button => {},
      }
   }

   async fn discord_response(tag: Hook, request: Request, status: u16, body: &Body) {
      if !(200..300).contains(&status) {
         return;
      }
      match tag {
         Hook::Enroll => {
            if let Some(id) = logic::quest_in_path(&request.path) {
               log(&format!("you accepted quest {id}"));
               start(id);
            }
         },
         Hook::List => {
            if let Some(list) = body.json().and_then(|json| json.get("quests")) {
               look(&list.items()).await;
            }
         },
         _ => {},
      }
   }

   async fn ui_event(tag: Hook, event: UiEvent, _place: Place) {
      if matches!((tag, event), (Hook::Button, UiEvent::Press)) {
         match Options::load().quest_button_left_click_action {
            ButtonAction::OpenQuests => {
               if open_url(QUEST_PAGE).is_err() {
                  toast("Quest Completer: couldn't open the Quests page");
               }
            },
            ButtonAction::QueueAll => complete_all_manual().await,
            ButtonAction::PluginSettings => {
               let _ = open_sunbird_settings(Some("hc-quest-completer"));
            },
            ButtonAction::Nothing => {},
         }
      }
   }

   async fn setting_changed(key: OptionsKey, _options: Options) {
      match key {
         OptionsKey::Interval
         | OptionsKey::AllAccepted
         | OptionsKey::PauseComplete
         | OptionsKey::PauseEnroll => restart_poll(),
         OptionsKey::QuestButtonDisplay => refresh_button(),
         _ => {},
      }
   }
}
