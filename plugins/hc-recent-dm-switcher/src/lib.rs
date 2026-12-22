mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use logic::{
   Dm,
   Keys,
   Order,
};
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      now,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   stores::{
      Cell,
      sql,
   },
   types::Place,
   ui::{
      Mounted,
      Shortcut,
      add_shortcut,
      current_place,
      navigate,
      toast,
   },
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Sort {
   #[choice(value = "visited", label = "Most recently opened")]
   Visited,
   #[choice(value = "messages", label = "Newest message")]
   Messages,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "forward",
      title = "Next DM",
      description = "The keys that step to the next recent DM, like Ctrl+Tab. Needs Ctrl or Alt",
      default = "Ctrl+Tab"
   )]
   forward: String,
   #[setting(
      key = "back",
      title = "Previous DM",
      description = "The keys that step back, like Ctrl+Shift+Tab. Leave it empty for none",
      default = "Ctrl+Shift+Tab"
   )]
   back:    String,
   #[setting(
      key = "order",
      title = "Order",
      description = "Most recently opened works like Alt+Tab: one press goes back to the DM you were just in",
      default = Sort::Visited
   )]
   order:   Sort,
   #[setting(
      key = "groups",
      title = "Group DMs",
      description = "Step through group DMs too",
      default = true
   )]
   groups:  bool,
   #[setting(
      key = "count",
      title = "How many DMs",
      description = "How many recent DMs to step through, from 2 to 100",
      default = 20.0
   )]
   count:   f64,
   #[setting(
      key = "streak",
      title = "Keep stepping for (ms)",
      description = "Presses closer together than this keep going down the same list, like holding Ctrl in Alt+Tab. From 200 to 10000",
      default = 1500.0
   )]
   streak:  f64,
   #[setting(
      key = "toast",
      title = "Show where you are",
      description = "Show a toast like 2/5 · Name on each step",
      default = true
   )]
   toast:   bool,
}

const FORWARD: u32 = 0;
const BACK: u32 = 1;
const SENT: u32 = 2;
/// How many opened DMs are remembered for the order.
const REMEMBERED: usize = 200;

#[derive(Default)]
struct State {
   keys:     Vec<Mounted>,
   hook:     Option<Subscription>,
   visited:  Vec<u64>,
   /// The list a run of quick presses steps through, and where it is.
   snapshot: Vec<Dm>,
   at:       Option<usize>,
   pressed:  u64,
   busy:     bool,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn log(text: &str) {
   write(Level::Info, &format!("hc-recent-dm-switcher: {text}"));
}

fn text_of(cell: Option<&Cell>) -> Option<String> {
   match cell? {
      Cell::Text(text) => Some(text.clone()),
      Cell::Blob(bytes) => String::from_utf8(bytes.clone()).ok(),
      Cell::Integer(number) => Some(number.to_string()),
      _ => None,
   }
}

fn snowflake(value: &Value) -> Option<u64> {
   value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
}

fn mount(tag: u32, text: &str) -> Option<Mounted> {
   if text.trim().is_empty() {
      return None;
   }
   let Some(Keys { key, ctrl, shift, alt }) = logic::parse_keys(text) else {
      toast(&format!("Recent DM Switcher: \"{text}\" needs Ctrl or Alt and one key"));
      return None;
   };
   add_shortcut(tag, &Shortcut { key, ctrl, shift, alt })
      .inspect_err(|err| {
         log(&format!("no shortcut {text}: {}", err.name()));
         toast(&format!("Recent DM Switcher: this build can't take {text}"));
      })
      .ok()
}

fn mount_keys(options: &Options) {
   STATE.with_borrow_mut(|state| state.keys.clear());
   let keys: Vec<Mounted> = [(FORWARD, &options.forward), (BACK, &options.back)]
      .into_iter()
      .filter_map(|(tag, text)| mount(tag, text))
      .collect();
   STATE.with_borrow_mut(|state| state.keys = keys);
}

fn visit(id: u64) {
   STATE.with_borrow_mut(|state| logic::visit(&mut state.visited, id, REMEMBERED));
}

/// Every DM, and group DM when wanted, the cache holds, without names yet.
async fn cached_dms(groups: bool) -> Vec<(Dm, Value)> {
   let kinds = if groups { "(1, 3)" } else { "(1)" };
   let query = format!("SELECT CAST(v AS TEXT) FROM channels WHERE json_extract(CAST(v AS TEXT), '$.type') IN {kinds}");
   let rows = match sql(query, Vec::new()).await {
      Ok(rows) => rows.rows,
      Err(err) => {
         log(&format!("could not read the DMs: {err}"));
         return Vec::new();
      },
   };
   rows
      .iter()
      .filter_map(|row| Value::parse(&text_of(row.first())?))
      .filter_map(|json| {
         let id = snowflake(&json.get("id")?)?;
         let last = json.get("last_message_id").as_ref().and_then(snowflake).unwrap_or(0);
         Some((
            Dm {
               id,
               name: String::new(),
               last,
            },
            json,
         ))
      })
      .collect()
}

fn people(json: &Value) -> Vec<u64> {
   let mut ids = Vec::new();
   for key in ["recipient_ids", "recipients"] {
      for item in json.get(key).map(|list| list.items()).unwrap_or_default() {
         ids.extend(snowflake(&item).or_else(|| item.get("id").as_ref().and_then(snowflake)));
      }
   }
   ids
}

/// Display names for `ids` from the cache, in the same order.
async fn names(ids: &[u64]) -> Vec<Option<String>> {
   if ids.is_empty() {
      return Vec::new();
   }
   let marks = vec!["?"; ids.len()].join(", ");
   let query = format!(
      "SELECT k, coalesce(json_extract(CAST(v AS TEXT), '$.global_name'), json_extract(CAST(v AS TEXT), '$.username')) \
       FROM users WHERE k IN ({marks})"
   );
   let found: Vec<(u64, String)> = sql(query, ids.iter().map(|id| format!("{id:020}")).collect())
      .await
      .map(|rows| {
         rows
            .rows
            .iter()
            .filter_map(|row| Some((text_of(row.first())?.parse().ok()?, text_of(row.get(1))?)))
            .collect()
      })
      .unwrap_or_default();
   ids.iter().map(|id| found.iter().find(|(seen, _)| seen == id).map(|(_, name)| name.clone())).collect()
}

/// The list to step through, named.
async fn build(options: &Options) -> Vec<Dm> {
   let cached = cached_dms(options.groups).await;
   let order = match options.order {
      Sort::Visited => Order::Visited,
      Sort::Messages => Order::Messages,
   };
   let visited = STATE.with_borrow(|state| state.visited.clone());
   let list = logic::ordered(cached.iter().map(|(dm, _)| dm.clone()).collect(), &visited, order, logic::clamp_most(options.count));
   let mut named = Vec::with_capacity(list.len());
   for mut dm in list {
      let Some((_, json)) = cached.iter().find(|(seen, _)| seen.id == dm.id) else {
         continue;
      };
      let ids = people(json);
      let found: Vec<String> = names(&ids[..ids.len().min(10)]).await.into_iter().flatten().collect();
      let own = json.get("name").and_then(|name| name.text());
      dm.name = if json.get("type").and_then(|kind| kind.unsigned()) == Some(3) {
         logic::group_name(own.as_deref(), &found)
      } else {
         found.into_iter().next().unwrap_or_else(|| "Someone".to_owned())
      };
      named.push(dm);
   }
   named
}

async fn press(forward: bool) {
   if STATE.with_borrow(|state| state.busy) {
      return;
   }
   let options = Options::load();
   let at_ms = now();
   let here = current_place().channel;
   let fresh = STATE.with_borrow(|state| {
      state.snapshot.is_empty() || at_ms.saturating_sub(state.pressed) > logic::clamp_streak(options.streak)
   });
   if fresh {
      STATE.with_borrow_mut(|state| state.busy = true);
      if let Some(here) = here
         && current_place().guild.is_none()
      {
         visit(here);
      }
      let list = build(&options).await;
      STATE.with_borrow_mut(|state| {
         state.at = here.and_then(|here| list.iter().position(|dm| dm.id == here));
         state.snapshot = list;
         state.busy = false;
      });
   }
   let (target, label) = STATE.with_borrow_mut(|state| {
      state.pressed = at_ms;
      let next = logic::step(state.snapshot.len(), state.at, forward)?;
      state.at = Some(next);
      let dm = &state.snapshot[next];
      Some((dm.id, logic::label(next, state.snapshot.len(), &dm.name)))
   })
   .unzip();
   let Some(target) = target else {
      toast("Recent DM Switcher: no DMs yet");
      return;
   };
   match navigate(None, target, None) {
      Ok(()) => {
         if options.toast
            && let Some(label) = label
         {
            toast(&label);
         }
      },
      Err(err) => toast(&format!("Recent DM Switcher: could not open it ({})", err.name())),
   }
}

struct RecentDmSwitcher;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Ctrl+Tab steps through your recent DMs, and Ctrl+Shift+Tab steps back",
   version: "0.1.0",
   author: "Halo (from Equicord's RecentDMSwitcher)",
   enabled: false,
)]
impl Plugin for RecentDmSwitcher {
   async fn init() -> Result<(), String> {
      mount_keys(&Options::load());
      let filter = Filter {
         channel: None,
         guild:   None,
         author:  current_user(),
      };
      let hook = subscribe(SENT, "MESSAGE_CREATE", filter).inspect_err(|err| log(&format!("no MESSAGE_CREATE: {err:?}"))).ok();
      STATE.with_borrow_mut(|state| state.hook = hook);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::Forward | OptionsKey::Back) {
         mount_keys(&options);
      }
      STATE.with_borrow_mut(|state| state.snapshot.clear());
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if !matches!(event, Event::Press) {
         return;
      }
      match tag {
         FORWARD => press(true).await,
         BACK => press(false).await,
         _ => {},
      }
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      // A DM you write in counts as one you opened.
      if payload.guild().is_none()
         && payload.author().is_some()
         && payload.author() == current_user()
         && let Some(channel) = payload.channel()
      {
         visit(channel);
      }
   }
}
