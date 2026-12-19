mod logic;

use std::{cell::{Cell, RefCell}, collections::BTreeSet};

use exports::sunbird::plugin::ui_handler::Event;
use logic::{
   Account,
   AccountRequest,
   Quest,
   Requirement,
   Status,
   Task,
   TaskKind,
};
use sunbird::plugin::{
   discord::{RequestError, get},
   host::{current_user, defer, local_offset, now, sleep},
   json::{Kind, Value},
   log::{Level, write},
   settings::{self, Choice, Kind as Setting, Select, Spec, SwitchSpec, Value as SettingValue},
   types::{Icon, Place},
   ui::{
      Align, Button, ButtonStyle, Checkbox, Component, Dialog, DialogSize, Mounted, Node, Progress,
      Scroll, Space, Stack, Text, TextStyle, UiError, mount, notify, open_dialog,
      open_sunbird_settings, open_url, toast,
   },
};
use sunbird_sdk::Slot;

const ID: &str = "hc-quest-completer";
const QUESTS: &str = "/quests/@me";
const QUEST_PAGE: &str = "discord://-/quest-home";
const BUTTON: u32 = 1;
const REFRESH: u32 = 2;
const NATIVE: u32 = 3;
const SETTINGS: u32 = 4;
const CLOSE: u32 = 5;
const ROOT: u32 = 6;
const CONTENT: u32 = 7;
const POLL: u32 = 8;
const IGNORE_ALL: u32 = 9;
const RESET_IGNORED: u32 = 10;
const CHOOSE_TYPES: u32 = 11;
const SHOW_QUESTS: u32 = 12;
const EXPIRY: u32 = 13;
const PREVIOUS: u32 = 14;
const NEXT: u32 = 15;
const TYPE_BASE: u32 = 100;

const DISPLAY: &str = "questButtonDisplay";
const INDICATOR: &str = "questButtonIndicator";
const ACTION: &str = "questButtonLeftClickAction";
const INTERVAL: &str = "questFetchInterval";
const INCLUDED: &str = "questButtonIncludedTypes";
const IGNORED: &str = "ignoredQuestIDs";
const SHOW_IGNORED: &str = "showIgnoredQuests";
const ARCHIVE: &str = "showPastQuests";
const NEW_NOTICE: &str = "notifyOnNewQuests";
const COMPLETE_NOTICE: &str = "notifyOnQuestComplete";
const MUTE: &str = "muteNotices";


#[derive(PartialEq)]
struct Snapshot {
   quests: Vec<Quest>,
   excluded: usize,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Load {
   #[default]
   Idle,
   Loading,
   Loaded,
   Failed,
   SignedOut,
   RateLimited(u64),
}

struct Open {
   _mounted: Mounted,
   root: Node,
   content: Node,
   types: bool,
}

struct QuestButton {
   node: Node,
   _mounted: Mounted,
   label: String,
   active: bool,
}

#[derive(Default)]
struct State {
   snapshot: Option<Snapshot>,
   load: Load,
   in_flight: bool,
   poll: u64,
   account: Account,
   rows: RefCell<logic::RowActions>,
   page: Cell<usize>,
   legacy_ignored: Option<String>,
   expiry: Option<u64>,
   expiry_generation: u64,
   open: Option<Open>,
   button: Option<QuestButton>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn spec(key: &str, title: &str, description: &str, kind: Setting) -> Spec {
   Spec {
      key: key.to_owned(),
      title: title.to_owned(),
      description: Some(description.to_owned()),
      kind,
   }
}

fn select(default: &str, values: &[(&str, &str)]) -> Setting {
   Setting::Select(Select {
      default: default.to_owned(),
      options: values.iter().map(|&(value, label)| Choice {
         value: value.to_owned(),
         label: label.to_owned(),
      }).collect(),
   })
}

const fn switch(default: bool) -> Setting {
   Setting::Switch(SwitchSpec { default, holds: None })
}

fn settings_page(ignored: Option<Spec>) -> Vec<Spec> {
   let mut specs = vec![
      spec("openDashboard", "Open quest dashboard", "See your quest requirements and progress",
         Setting::Button(None)),
      spec(DISPLAY, "Server list quest button", "Choose when to show the button under Home",
         select("always", &[
            ("always", "Always"), ("unclaimed", "When quests are waiting"), ("never", "Never"),
         ])),
      spec(ACTION, "Quest button click", "Choose what pressing the server list button opens",
         select("show-quests", &[
            ("show-quests", "Quest dashboard"), ("open-quests", "Discord Quests"),
            ("plugin-settings", "Plugin settings"),
            ("nothing", "Nothing"),
         ])),
      spec(INDICATOR, "Quest button count", "Choose how the button marks quests that are waiting",
         select("both", &[
            ("both", "Count and highlight"), ("badge", "Count"), ("pill", "Highlight"),
            ("none", "Neither"),
         ])),
      spec(INTERVAL, "Refresh interval in seconds",
         "Set 0 for manual refresh only. Automatic refresh runs every 30 minutes to 12 hours",
         Setting::Number(1_800.0)),
      spec(INCLUDED, "Counted quest types",
         "Choose types in the dashboard. This list controls the count and notices",
         Setting::Text(logic::COUNTED_TYPES.to_owned())),
   ];
   specs.extend(ignored);
   specs.extend([
      spec(SHOW_IGNORED, "Show ignored quests", "Display these quests with an Ignored label",
         switch(false)),
      spec(ARCHIVE, "Show past quests", "Include ended quests and claimed rewards in the dashboard",
         switch(false)),
      spec(NEW_NOTICE, "New quest notice", "Show a banner when a new quest is available",
         switch(true)),
      spec(COMPLETE_NOTICE, "Quest completed notice",
         "Show a banner when Discord reports that a reward is ready", switch(true)),
      spec(MUTE, "Mute quest banners", "Mute new quest and quest completed banners", switch(false)),
   ]);
   specs
}

fn define_account_settings(state: &mut State) {
   let ignored = state.account.user.map(|account| {
      if state.legacy_ignored.is_none() {
         settings::define(&settings_page(Some(spec(IGNORED, "Ignored quests", "Saved quest IDs",
            Setting::Secret(String::new())))));
         let saved = text_setting(IGNORED);
         if let Some(bound) = logic::bind_legacy_ignored(&saved, account) {
            if settings::set(IGNORED, &SettingValue::Text(bound.clone())) {
               state.legacy_ignored = Some(bound);
            }
         } else {
            state.legacy_ignored = Some(saved);
         }
      }
      let legacy = state.legacy_ignored.as_deref().unwrap_or_default();
      spec(&logic::ignored_key(account), "Ignored quests",
         "Comma-separated quest IDs to ignore on this Discord account",
         Setting::Text(logic::legacy_ignored_for(legacy, account)))
   });
   settings::define(&settings_page(ignored));
}

fn text_setting(key: &str) -> String {
   match settings::get(key) {
      SettingValue::Text(value) => value,
      _ => String::new(),
   }
}

fn on(key: &str) -> bool {
   matches!(settings::get(key), SettingValue::Switch(true))
}

fn account_ignored(account: Option<u64>) -> BTreeSet<u64> {
   account.map_or_else(BTreeSet::new, |account| {
      logic::ignored_ids(&text_setting(&logic::ignored_key(account)))
   })
}

fn string(value: &Value, key: &str) -> Option<String> {
   value.get(key)?.text().filter(|value| !value.trim().is_empty())
}

fn number(value: &Value, key: &str) -> Option<f64> {
   value.get(key)?.number()
}

fn timestamp(value: &Value, key: &str) -> Option<u64> {
   string(value, key).as_deref().and_then(logic::timestamp_ms)
}

fn read_tasks(config: &Value, status: Option<&Value>) -> (Vec<Task>, Requirement) {
   let Some(task_config) = ["task_config_v2", "task_config"].into_iter().find_map(|key| {
      let task_config = config.get(key)?;
      let tasks = task_config.get("tasks")?;
      (!tasks.entries().is_empty()).then_some((task_config, tasks))
   }) else {
      return (Vec::new(), Requirement::Unknown);
   };
   let (task_config, tasks) = task_config;
   let progress = status.and_then(|status| status.get("progress"));
   let stream_seconds = status.and_then(|status| number(status, "stream_progress_seconds"));
   let application = config.get("application");
   let application_name = application.as_ref().and_then(|app| string(app, "name"));
   let application_id = application.as_ref().and_then(|app| app.get("id"))
      .and_then(|id| id.unsigned());
   let mut requirements = tasks.entries().into_iter().map(|(key, detail)| {
      let kind = TaskKind::read(&key);
      let specified = detail.get("applications").map(|items| items.items()).unwrap_or_default();
      let mut applications: Vec<_> = specified.iter()
         .filter_map(|item| string(item, "name"))
         .collect();
      if applications.is_empty()
         && !matches!(kind, TaskKind::Video | TaskKind::MobileVideo | TaskKind::Other)
         && (specified.is_empty() || (specified.len() == 1 && application_id.is_some()
            && specified[0].get("id").and_then(|id| id.unsigned()) == application_id))
         && let Some(app) = &application_name
      {
         applications.push(app.clone());
      }
      applications.sort_unstable();
      applications.dedup();
      let sample = progress.as_ref().and_then(|entries| {
         entries.get(&key).and_then(|entry| number(&entry, "value").or_else(|| entry.number()))
      });
      Task {
         kind,
         applications,
         target: number(&detail, "target").and_then(logic::valid_amount),
         reported: logic::reported_progress(kind, sample, stream_seconds),
      }
   }).collect::<Vec<_>>();
   requirements.sort_by_key(|task| task.kind.key());
   let operator = string(&task_config, "join_operator");
   (requirements, Requirement::read(operator.as_deref()))
}

fn read_quest(value: &Value) -> Option<Quest> {
   let id = value.get("id")?.unsigned()?;
   let config = value.get("config").filter(|config| config.kind() == Kind::Object)?;
   let status = value.get("user_status");
   let (tasks, join) = read_tasks(&config, status.as_ref());
   let name = config.get("messages").and_then(|messages| string(&messages, "quest_name"))
      .or_else(|| config.get("application").and_then(|app| string(&app, "name")))
      .unwrap_or_else(|| "Unnamed quest".to_owned());
   let rewards_config = config.get("rewards_config");
   let reward_items = rewards_config.as_ref().and_then(|rewards| rewards.get("rewards"))
      .map(|items| items.items()).unwrap_or_default();
   let mut rewards = Vec::new();
   let mut reward_types = Vec::new();
   for reward in reward_items {
      let orbs = number(&reward, "orb_quantity").filter(|amount| amount.is_finite() && *amount > 0.0);
      let kind = logic::reward_type(number(&reward, "type"));
      reward_types.push(if orbs.is_some() { "orbs" } else { kind });
      if let Some(name) = orbs.map(|amount| format!("{amount} Orbs"))
         .or_else(|| reward.get("messages").and_then(|messages| {
            string(&messages, "name").or_else(|| string(&messages, "name_with_article"))
         }))
      {
         rewards.push(name);
      }
   }
   let has = |key| status.as_ref().and_then(|status| timestamp(status, key)).is_some();
   Some(Quest {
      id, name, tasks, join, rewards, reward_types,
      expires: timestamp(&config, "expires_at"),
      reward_expires: rewards_config.as_ref().and_then(|config| timestamp(config, "rewards_expire_at")),
      enrolled: has("enrolled_at"),
      completed: has("completed_at"),
      claimed: has("claimed_at"),
   })
}

fn read_snapshot(body: &str, request: AccountRequest) -> Option<Snapshot> {
   let value = Value::parse(body)?;
   let array = value.get("quests")?;
   if array.kind() != Kind::Array {
      return None;
   }
   let items = array.items();
   let excluded = value.get("excluded_quests").map_or_else(Vec::new, |items| items.items());
   // The host picks the front session for GET when its worker runs.
   if std::iter::once(&value).chain(&items).chain(&excluded).any(|item| {
      item.get("user_status").and_then(|status| status.get("user_id"))
         .is_some_and(|owner| !request.matches_owner(owner.unsigned()))
   }) {
      return None;
   }
   let mut quests = items.iter().filter_map(read_quest).collect::<Vec<_>>();
   if !items.is_empty() && quests.is_empty() {
      return None;
   }
   quests.sort_by_key(|quest| quest.id);
   quests.dedup_by_key(|quest| quest.id);
   Some(Snapshot { quests, excluded: excluded.len() })
}

enum Ignore {
   Clear,
   Waiting,
   Row(u32),
}

fn set_ignored(action: Ignore) {
   let changed = STATE.with_borrow_mut(|state| sync_account(state, current_user()));
   if changed {
      update_views(false);
      return;
   }
   let Some((account, ids)) = STATE.with_borrow(|state| {
      let account = state.account.user?;
      let mut ids = BTreeSet::new();
      match action {
         Ignore::Clear => {},
         Ignore::Waiting => {
            ids = account_ignored(Some(account));
            if let Some(snapshot) = &state.snapshot {
               let time = now();
               ids.extend(snapshot.quests.iter().filter(|quest| quest.status(time).waiting())
                  .map(|quest| quest.id));
            }
         },
         Ignore::Row(tag) => {
            if state.open.as_ref()?.types {
               return None;
            }
            let (id, ignore) = state.rows.borrow().resolve(tag, state.account.request()?)?;
            ids = account_ignored(Some(account));
            if ignore { ids.insert(id); } else { ids.remove(&id); }
         }
      }
      Some((account, ids))
   }) else {
      return;
   };
   if settings::set(&logic::ignored_key(account), &SettingValue::Text(logic::ignored_text(&ids))) {
      update_views(false);
   } else {
      toast("Couldn't save ignored quests");
   }
}

fn open_quests() {
   if open_url(QUEST_PAGE).is_ok() {
      STATE.with_borrow_mut(|state| state.open = None);
   } else {
      toast("Couldn't open Quests. Find Quests in Discord's Discover tab.");
   }
}

fn open_settings() {
   if open_sunbird_settings(Some(ID)).is_err() {
      toast("Couldn't open the quest settings");
   } else {
      STATE.with_borrow_mut(|state| state.open = None);
   }
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack { gap, align, wrap: false }
}

fn words(value: impl Into<String>, style: TextStyle) -> Result<Node, UiError> {
   Node::create(CONTENT, &Component::Text(Text { value: value.into(), style, color: None }))
}

fn button(label: &str, style: ButtonStyle, active: bool, icon: Option<Icon>) -> Component {
   Component::Button(Button { label: label.to_owned(), icon, style, active, disabled: false })
}

fn add_button(root: &Node, tag: u32, label: &str) -> Result<(), UiError> {
   let node = Node::create(tag, &button(label, ButtonStyle::Secondary, false, None))?;
   root.insert(&node, None);
   Ok(())
}

fn date_label(at: u64) -> String {
   let offset = local_offset(at);
   let local = at.saturating_add_signed(i64::from(offset.unwrap_or(0)) * 1_000);
   let time = hcs_logic::local::iso_time(local);
   let (date, clock) = time.split_once('T').unwrap_or((&time, ""));
   let hour = clock.get(..2).and_then(|value| value.parse::<u8>().ok()).unwrap_or(0);
   let minute = clock.get(3..5).unwrap_or("00");
   let meridiem = if hour < 12 { "am" } else { "pm" };
   let hour = if hour.is_multiple_of(12) { 12 } else { hour % 12 };
   let zone = if offset.is_some() { "" } else { " UTC" };
   format!("{} at {hour}:{minute} {meridiem}{zone}", logic::short_date(date))
}

fn add_quest(list: &Node, quest: &Quest, status: Status, ignored: bool, action: Option<u32>) -> Result<(), UiError> {
   let row = Node::create(CONTENT, &Component::Column(stack(Space::Xs, Align::Stretch)))?;
   row.insert(&Node::create(CONTENT, &Component::Divider)?, None);
   let title = Node::create(CONTENT, &Component::Row(stack(Space::Sm, Align::Center)))?;
   let icon = match status {
      Status::RewardReady | Status::Claimed => "Trophy",
      _ => "Quests",
   };
   title.insert(&Node::create(CONTENT, &Component::Icon(Icon::Mana(icon.to_owned())))?, None);
   title.insert(&words(&quest.name, TextStyle::Heading)?, None);
   row.insert(&title, None);
   let mut detail = status.label().to_owned();
   if ignored {
      detail.push_str(" · Ignored");
   }
   if quest.completed && !quest.claimed {
      if let Some(deadline) = quest.reward_expires {
         detail.push_str(&format!(" · Claim by {}", date_label(deadline)));
      }
   } else if let Some(deadline) = quest.expires {
      detail.push_str(&format!(" · Task ends {}", date_label(deadline)));
   }
   row.insert(&words(detail, TextStyle::Muted)?, None);
   let requirements = match (quest.tasks.len(), quest.join) {
      (0, _) => Some("See the requirements in Discord"),
      (1, _) => None,
      (_, Requirement::All) => Some("Complete all of these tasks"),
      (_, Requirement::Any) => Some("Complete any one of these tasks"),
      (_, Requirement::Unknown) => Some("See Discord for how these tasks fit together"),
   };
   if let Some(label) = requirements {
      row.insert(&words(label, TextStyle::Muted)?, None);
   }
   for task in &quest.tasks {
      let label = if task.applications.is_empty() {
         task.kind.label().to_owned()
      } else {
         format!("{} · {}", task.kind.label(), task.applications.join(", "))
      };
      row.insert(&words(&label, TextStyle::Body)?, None);
      row.insert(&words(task.progress_text(), TextStyle::Muted)?, None);
      if let Some(value) = task.fraction()
         && let Ok(progress) = Node::create_progress(CONTENT, &Progress { label, value })
      {
         row.insert(&progress, None);
      }
   }
   let reward = Node::create(CONTENT, &Component::Row(Stack {
      gap: Space::Sm, align: Align::Center, wrap: true,
   }))?;
   if !quest.rewards.is_empty() {
      reward.insert(&Node::create(CONTENT, &Component::Icon(Icon::Mana("Gift".to_owned())))?, None);
      reward.insert(&words(quest.rewards.join(", "), TextStyle::Body)?, None);
   }
   if let Some(tag) = action {
      let label = if ignored { "Show again" } else { "Ignore" };
      let control = Node::create(tag, &button(label, ButtonStyle::Ghost, false, None))?;
      reward.insert(&control, None);
   }
   row.insert(&reward, None);
   list.insert(&row, None);
   Ok(())
}

fn contents(state: &State, ignored: &BTreeSet<u64>, time: u64) -> Result<Node, UiError> {
   state.rows.borrow_mut().clear();
   let content = Node::create(CONTENT, &Component::Column(stack(Space::Sm, Align::Stretch)))?;
   let message = match state.load {
      Load::Idle | Load::Loaded => None,
      Load::Loading => Some("Checking with Discord…".to_owned()),
      Load::Failed if state.snapshot.is_some() => Some(
         "Couldn't refresh quests. Showing the last list from Discord.".to_owned(),
      ),
      Load::Failed => Some("Couldn't load quests. Try refreshing.".to_owned()),
      Load::SignedOut => Some("Sign in to Discord, then refresh quests.".to_owned()),
      Load::RateLimited(until) => {
         let note = if state.snapshot.is_some() { " Showing the last list from Discord." } else { "" };
         Some(format!("Discord paused requests. Refresh after {}.{note}", date_label(until)))
      },
   };
   if let Some(message) = message {
      content.insert(&words(message, TextStyle::Muted)?, None);
   }
   let controls = Node::create(CONTENT, &Component::Row(Stack {
      gap: Space::Sm, align: Align::Center, wrap: true,
   }))?;
   let Some(snapshot) = &state.snapshot else {
      add_button(&controls, CHOOSE_TYPES, "Counted types")?;
      content.insert(&controls, None);
      return Ok(content);
   };
   let show_ignored = on(SHOW_IGNORED);
   let show_past = on(ARCHIVE);
   let mut rows = snapshot.quests.iter()
      .map(|quest| (quest, quest.status(time), ignored.contains(&quest.id)))
      .filter(|&(_, status, ignored)| (show_ignored || !ignored) && (show_past || status.waiting()))
      .collect::<Vec<_>>();
   rows.sort_by_key(|&(quest, status, ignored)| {
      (ignored, status, quest.deadline().unwrap_or(u64::MAX), quest.id)
   });
   let (page, pages) = logic::page_bounds(state.page.get(), rows.len());
   state.page.set(page);
   if rows.is_empty() {
      let message = if snapshot.quests.is_empty() {
         "Discord listed no quests."
      } else {
         "There are no quests in this view. Check the past and ignored quest settings."
      };
      content.insert(&words(message, TextStyle::Muted)?, None);
   } else {
      let list = Node::create(CONTENT, &Component::Scroll(Scroll {
         max_height: Some(410), columns: 2,
      }))?;
      if pages > 1 {
         for (tag, label, disabled) in [(PREVIOUS, "Previous", page == 0), (NEXT, "Next", page + 1 == pages)] {
            if tag == NEXT {
               controls.insert(&words(format!("{} of {pages}", page + 1), TextStyle::Body)?, None);
            }
            let control = Component::Button(Button {
               label: label.to_owned(), style: ButtonStyle::Secondary, active: false, icon: None, disabled,
            });
            controls.insert(&Node::create(tag, &control)?, None);
         }
      }
      for (quest, status, ignored) in rows.into_iter().skip(page * logic::PAGE_SIZE).take(logic::PAGE_SIZE) {
         let action = state.account.request().filter(|_| ignored || status.waiting())
            .map(|owner| state.rows.borrow_mut().add(owner, quest.id, !ignored));
         add_quest(&list, quest, status, ignored, action)?;
      }
      content.insert(&list, None);
   }
   if pages == 0 && snapshot.excluded > 0 {
      let message = if snapshot.excluded == 1 {
         "Discord listed 1 quest as unavailable for this account.".to_owned()
      } else {
         format!("Discord listed {} quests as unavailable for this account.", snapshot.excluded)
      };
      content.insert(&words(message, TextStyle::Muted)?, None);
   }
   add_button(&controls, CHOOSE_TYPES, "Counted types")?;
   if snapshot.quests.iter().any(|quest| {
      quest.status(time).waiting() && !ignored.contains(&quest.id)
   }) {
      add_button(&controls, IGNORE_ALL, "Ignore all waiting")?;
   }
   if !ignored.is_empty() {
      add_button(&controls, RESET_IGNORED, "Reset ignored")?;
   }
   content.insert(&controls, None);
   Ok(content)
}

fn counted_types() -> Result<Node, UiError> {
   let content = Node::create(CONTENT, &Component::Column(stack(Space::Sm, Align::Stretch)))?;
   content.insert(&words("The count and banners use these task and reward types.",
      TextStyle::Muted)?, None);
   let list = Node::create(CONTENT, &Component::Scroll(Scroll {
      max_height: Some(420),
      columns: 1,
   }))?;
   let selected = text_setting(INCLUDED);
   let selected = logic::count_filter(&selected);
   for (tag, &(key, label)) in (TYPE_BASE..).zip(logic::TYPE_CHOICES) {
      let option = Node::create_checkbox(tag, &Checkbox {
         label: label.to_owned(),
         checked: selected.contains(key),
      })?;
      list.insert(&option, None);
   }
   content.insert(&list, None);
   add_button(&content, SHOW_QUESTS, "Back to quests")?;
   Ok(content)
}

fn set_picker(show: bool) {
   STATE.with_borrow_mut(|state| {
      if let Some(open) = &mut state.open {
         open.types = show;
      }
   });
   update_views(true);
}

fn toggle_type(tag: u32, checked: bool) {
   let index = tag.checked_sub(TYPE_BASE).and_then(|index| usize::try_from(index).ok());
   if let Some(&(key, _)) = index.and_then(|index| logic::TYPE_CHOICES.get(index)) {
      let selected = logic::count_type(&text_setting(INCLUDED), key, checked);
      if !settings::set(INCLUDED, &SettingValue::Text(selected)) {
         toast("Couldn't save counted quest types");
      }
      update_views(true);
   }
}

fn build_dialog(state: &State) -> Result<Open, UiError> {
   state.page.set(0);
   let root = Node::create(ROOT, &Component::Column(stack(Space::Md, Align::Stretch)))?;
   let content = contents(state, &account_ignored(state.account.user), now())?;
   root.insert(&content, None);
   let footer = Node::create(CONTENT, &Component::Row(stack(Space::Sm, Align::Center)))?;
   add_button(&footer, CLOSE, "Close")?;
   add_button(&footer, SETTINGS, "Settings")?;
   add_button(&footer, REFRESH, "Refresh")?;
   let native = Node::create(NATIVE, &button("Open Discord Quests", ButtonStyle::Primary, false, None))?;
   footer.insert(&native, None);
   let mounted = open_dialog(&Dialog {
      title: "Quests".to_owned(),
      subtitle: Some("Accept quests, complete tasks and claim rewards in Discord.".to_owned()),
      size: DialogSize::Large,
   }, &root, Some(&footer))?;
   Ok(Open { _mounted: mounted, root, content, types: false })
}

fn warning(err: UiError) {
   write(Level::Warn, &format!("{ID}: quest controls unavailable ({})", err.name()));
}

fn update_button(state: &mut State, label: String, active: bool) -> Result<(), UiError> {
   if let Some(button) = &state.button
      && button.label == label && button.active == active
   {
      return Ok(());
   }
   let glyph = if active { "QuestsNotification" } else { "Quests" };
   let component = button(&label, ButtonStyle::Secondary, active, Some(Icon::Mana(glyph.to_owned())));
   if let Some(button) = &mut state.button {
      button.node.update(&component)?;
      button.label = label;
      button.active = active;
   } else {
      let node = Node::create(BUTTON, &component)?;
      let mounted = mount(Slot::ServerList.name(), &node)?;
      state.button = Some(QuestButton { node, _mounted: mounted, label, active });
   }
   Ok(())
}

fn schedule_expiry(state: &mut State, time: u64) {
   let next = state.snapshot.as_ref().and_then(|snapshot| logic::next_expiry(&snapshot.quests, time));
   if state.expiry != next {
      state.expiry = next;
      state.expiry_generation = state.expiry_generation.wrapping_add(1);
      if next.is_some() {
         defer(EXPIRY, state.expiry_generation);
      }
   }
}

fn update_views(redraw_picker: bool) {
   let display = text_setting(DISPLAY);
   let indicator = text_setting(INDICATOR);
   let counted = text_setting(INCLUDED);
   let counted = logic::count_filter(&counted);
   let time = now();
   STATE.with_borrow_mut(|state| {
      let ignored = account_ignored(state.account.user);
      schedule_expiry(state, time);
      let count = state.snapshot.as_ref().map_or(0, |snapshot| {
         snapshot.quests.iter().filter(|quest| {
            quest.status(time).waiting() && !ignored.contains(&quest.id) && quest.counted(&counted)
         }).count()
      });
      if display == "never" || (display == "unclaimed" && count == 0) {
         state.button = None;
      } else {
         let label = logic::rail_count(count, &indicator);
         let active = count > 0 && matches!(indicator.as_str(), "both" | "pill");
         if let Err(err) = update_button(state, label, active) {
            warning(err);
         }
      }
      if state.open.is_some() {
         let content = if state.open.as_ref().is_some_and(|open| open.types) {
            if !redraw_picker {
               return;
            }
            counted_types()
         } else {
            contents(state, &ignored, time)
         };
         match content {
            Ok(content) => {
               if let Some(open) = &mut state.open {
                  open.root.remove(&open.content);
                  open.root.insert(&content, None);
                  open.content = content;
               }
            },
            Err(err) => warning(err),
         }
      }
   });
}

fn announce(previous: Option<&Snapshot>, snapshot: &Snapshot, account: u64) {
   let Some(previous) = previous.filter(|_| !on(MUTE)) else {
      return;
   };
   let included = text_setting(INCLUDED);
   let included = logic::count_filter(&included);
   let ignored = account_ignored(Some(account));
   let time = now();
   let new = on(NEW_NOTICE);
   let complete = on(COMPLETE_NOTICE);
   let mut available = Vec::new();
   let mut finished = Vec::new();
   for quest in &snapshot.quests {
      if ignored.contains(&quest.id) || !quest.counted(&included) {
         continue;
      }
      let prior = previous.quests.binary_search_by_key(&quest.id, |item| item.id)
         .ok().and_then(|index| previous.quests.get(index));
      match (quest.status(time), prior) {
         (Status::Available, None) if new => available.push(quest.name.as_str()),
         (Status::RewardReady, Some(prior)) if complete && !prior.completed && !prior.claimed => {
            finished.push(quest.name.as_str());
         },
         _ => {},
      }
   }
   for (names, single, multiple) in [
      (available, "New quest", "new quests"),
      (finished, "Quest reward ready", "quest rewards ready"),
   ] {
      match names.as_slice() {
         [] => {},
         [name] => notify(single, Some(name), false),
         [name, ..] => notify(&format!("{} {multiple}", names.len()), Some(name), false),
      }
   }
}

fn sync_account(state: &mut State, account: Option<u64>) -> bool {
   if !state.account.switch(account) {
      return false;
   }
   state.snapshot = None;
   state.rows.borrow_mut().clear();
   state.page.set(0);
   state.load = if account.is_some() { Load::Idle } else { Load::SignedOut };
   state.in_flight = false;
   state.expiry = None;
   state.expiry_generation = state.expiry_generation.wrapping_add(1);
   define_account_settings(state);
   true
}

fn request_is_current(request: AccountRequest) -> bool {
   let (changed, current) = STATE.with_borrow_mut(|state| {
      let changed = sync_account(state, current_user());
      (changed, state.account.request() == Some(request))
   });
   if changed {
      update_views(false);
   }
   current
}

fn start_request(state: &mut State) -> Option<AccountRequest> {
   let Some(request) = state.account.request() else {
      state.load = Load::SignedOut;
      return None;
   };
   if state.in_flight {
      return None;
   }
   if now() < state.account.next_allowed {
      state.load = Load::RateLimited(state.account.next_allowed);
      return None;
   }
   state.in_flight = true;
   if state.load == Load::Idle {
      state.load = Load::Loading;
   }
   Some(request)
}

async fn refresh() {
   let (request, redraw) = STATE.with_borrow_mut(|state| {
      let changed = sync_account(state, current_user());
      let previous = state.load;
      let request = start_request(state);
      (request, changed || previous != state.load)
   });
   if redraw {
      update_views(false);
   }
   let Some(request) = request else {
      return;
   };
   let mut attempt = 0;
   let result = loop {
      let result = get(QUESTS.to_owned()).await;
      if matches!(&result, Err(RequestError::NoSessionYet))
         && let Some(delay) = logic::session_retry_delay(attempt)
      {
         if !request_is_current(request) {
            return;
         }
         sleep(delay).await;
         if !request_is_current(request) {
            return;
         }
         attempt += 1;
      } else {
         break result;
      }
   };
   let snapshot = result.as_ref().ok().filter(|reply| (200..300).contains(&reply.status))
      .and_then(|reply| read_snapshot(&reply.body, request));
   let redraw = STATE.with_borrow_mut(|state| {
      let changed = sync_account(state, current_user());
      if state.account.request() != Some(request) {
         return changed;
      }
      let previous = state.load;
      state.in_flight = false;
      let mut redraw = false;
      state.load = match result {
         Ok(reply) if (200..300).contains(&reply.status) => match snapshot {
            Some(snapshot) => {
               if state.snapshot.as_ref() != Some(&snapshot) {
                  announce(state.snapshot.as_ref(), &snapshot, request.user);
                  redraw = true;
                  state.snapshot = Some(snapshot);
               }
               state.account.next_allowed = 0;
               Load::Loaded
            },
            None => Load::Failed,
         },
         Ok(reply) if reply.status == 429 => {
            let delay = Value::parse(&reply.body).and_then(|value| number(&value, "retry_after"));
            state.account.next_allowed = logic::retry_at(now(), delay);
            Load::RateLimited(state.account.next_allowed)
         },
         Err(RequestError::NoSessionYet)
         | Ok(sunbird::plugin::discord::Response { status: 401 | 403, .. }) => {
            redraw = state.snapshot.take().is_some();
            Load::SignedOut
         },
         _ => Load::Failed,
      };
      redraw || previous != state.load
   });
   if redraw {
      update_views(false);
   }
}

async fn redraw_at_expiry(generation: u64) {
   loop {
      let deadline = STATE.with_borrow(|state| {
         (state.expiry_generation == generation).then_some(state.expiry).flatten()
      });
      let Some(deadline) = deadline else {
         return;
      };
      let remaining = deadline.saturating_sub(now());
      if remaining == 0 {
         STATE.with_borrow_mut(|state| {
            sync_account(state, current_user());
         });
         update_views(false);
         return;
      }
      let delay = u32::try_from(remaining.min(3_600_000)).unwrap_or(3_600_000);
      sleep(delay).await;
   }
}

async fn show_dashboard() {
   let changed = STATE.with_borrow_mut(|state| sync_account(state, current_user()));
   if changed {
      update_views(false);
   }
   let opened = STATE.with_borrow_mut(|state| {
      if state.open.is_some() {
         return true;
      }
      match build_dialog(state) {
         Ok(open) => {
            state.open = Some(open);
            true
         },
         Err(err) => {
            warning(err);
            false
         },
      }
   });
   if opened {
      refresh().await;
   } else {
      toast("Couldn't open the quest dashboard");
   }
}

fn schedule_poll() {
   let run = STATE.with_borrow_mut(|state| {
      state.poll = state.poll.wrapping_add(1);
      state.poll
   });
   defer(POLL, run);
}

struct QuestCompleter;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [discord_read],
   enabled: false,
   description: "See quest requirements and Discord progress, and open the Quests page",
   version: "0.5.2",
   author: "DavidHiFi",
)]
impl Plugin for QuestCompleter {
   async fn init() -> Result<(), String> {
      STATE.with_borrow_mut(|state| {
         if !sync_account(state, current_user()) {
            state.load = Load::SignedOut;
            define_account_settings(state);
         }
      });
      update_views(false);
      schedule_poll();
      Ok(())
   }

   async fn deferred(tag: u32, generation: u64) {
      if tag == EXPIRY {
         redraw_at_expiry(generation).await;
         return;
      }
      if tag != POLL {
         return;
      }
      let SettingValue::Number(seconds) = settings::get(INTERVAL) else {
         return;
      };
      let Some(interval) = logic::polling_delay(seconds) else {
         return;
      };
      while STATE.with_borrow(|state| state.poll == generation) {
         refresh().await;
         let delay = if current_user().is_some() { interval } else { 10_000 };
         let next = now().saturating_add(u64::from(delay));
         while STATE.with_borrow(|state| state.poll == generation) && now() < next {
            let remaining = next.saturating_sub(now()).min(60_000);
            sleep(u32::try_from(remaining).unwrap_or_default()).await;
         }
      }
   }

   async fn account_switched(user: u64) {
      let account = current_user();
      if account != Some(user) {
         return;
      }
      let (changed, open) = STATE.with_borrow_mut(|state| {
         let changed = sync_account(state, account);
         (changed, state.open.is_some())
      });
      if changed {
         update_views(false);
      }
      schedule_poll();
      if open {
         refresh().await;
      }
   }

   async fn setting_changed(key: String, _value: SettingValue) {
      STATE.with_borrow_mut(|state| {
         sync_account(state, current_user());
      });
      if key == INTERVAL {
         schedule_poll();
      }
      update_views(key == INCLUDED);
   }

   async fn setting_pressed(key: String) {
      if key == "openDashboard" {
         show_dashboard().await;
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      match (tag, event) {
         (BUTTON, Event::Press) => match text_setting(ACTION).as_str() {
            "open-quests" => open_quests(),
            "plugin-settings" => open_settings(),
            "nothing" => {},
            _ => show_dashboard().await,
         },
         (NATIVE, Event::Press) => open_quests(),
         (SETTINGS, Event::Press) => open_settings(),
         (REFRESH, Event::Press) => refresh().await,
         (PREVIOUS | NEXT, Event::Press) => {
            STATE.with_borrow(|state| {
               let page = state.page.get();
               state.page.set(if tag == NEXT { page.saturating_add(1) } else { page.saturating_sub(1) });
            });
            update_views(false);
         },
         (IGNORE_ALL, Event::Press) => set_ignored(Ignore::Waiting),
         (RESET_IGNORED, Event::Press) => set_ignored(Ignore::Clear),
         (1000.., Event::Press) => set_ignored(Ignore::Row(tag)),
         (CHOOSE_TYPES, Event::Press) => set_picker(true),
         (SHOW_QUESTS, Event::Press) => set_picker(false),
         (TYPE_BASE.., Event::Toggled(checked)) => toggle_type(tag, checked),
         (ROOT, Event::Dismissed) | (CLOSE, Event::Press) => {
            STATE.with_borrow_mut(|state| state.open = None);
         },
         _ => {},
      }
   }
}
