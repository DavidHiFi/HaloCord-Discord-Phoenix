//! Pin DMs: Pin DM and Unpin DM in a person's menu, a pin after a pinned person's name in the
//! DM list, and `/pinned` for links that open each pinned DM.
//!
//! Phoenix orders its DM list by each DM's last message and has no hook to put DMs first, and
//! changing a DM's last message id would mark it unread and ack the wrong message, so pinned DMs
//! are marked and listed rather than moved.
mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use logic::Entry;
use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use sunbird::plugin::{
   commands::{
      Argument,
      Command,
      Outcome,
      declare,
   },
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::current_user,
   log::{
      Level,
      write,
   },
   storage,
   stores::{
      Cell,
      sql,
   },
   types::Place,
   ui::{
      Action,
      Choice,
      Decorator,
      DmSection,
      MenuAction,
      MenuTarget,
      Piece,
      Rendered,
      add_menu_action,
      decorate,
      set_dm_list_sections,
      toast,
   },
};
use sunbird_sdk::{
   Decoration,
   Event,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "markPinned",
      title = "Mark pinned DMs",
      description = "Show a pin after the name of someone whose DM you pinned (also in server member lists)",
      default = true
   )]
   mark:    bool,
   #[setting(
      key = "mark",
      title = "Mark",
      description = "What is shown after a pinned person's name",
      default = "📌"
   )]
   symbol:  String,
   #[setting(
      key = "pinnedCommand",
      title = "/pinned command",
      description = "/pinned lists your pinned DMs with a link that opens each one",
      default = true
   )]
   command: bool,
   #[setting(
      key = "pinnedSection",
      title = "Pinned section",
      description = "Show your pinned DMs in their own section at the top of the DM list",
      default = true
   )]
   section: bool,
   #[setting(
      key = "sectionTitle",
      title = "Section title",
      description = "The heading above the pinned DMs",
      default = "Pinned"
   )]
   section_title: String,
   #[setting(
      key = "startCollapsed",
      title = "Start collapsed",
      description = "Draw the pinned section closed when the plugin loads",
      default = false
   )]
   start_collapsed: bool,
}

const PIN: u32 = 1;
const UNPIN: u32 = 2;
const DRAW: u32 = 3;
const PINNED: u32 = 4;
const CHANNELS: u32 = 5;
const TOGGLE: u32 = 6;

#[derive(Default)]
struct State {
   account:   Option<u64>,
   /// Pinned DM channel ids, first pinned first.
   pins:      Vec<u64>,
   /// The one-to-one DM channel with each person, from Discord's cache.
   dm_of:     HashMap<u64, u64>,
   rows:      Vec<Action>,
   command:   Option<Command>,
   decorator: Option<Decorator>,
   hooks:     Vec<Subscription>,
   /// Whether the pinned section is drawn closed.
   collapsed: bool,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn log(text: &str) {
   write(Level::Warn, &format!("hc-halo-pin-dms: {text}"));
}

fn cell_u64(cell: Option<&Cell>) -> Option<u64> {
   match cell {
      Some(Cell::Text(text)) => text.parse().ok(),
      Some(Cell::Integer(n)) => u64::try_from(*n).ok(),
      _ => None,
   }
}

fn cell_text(cell: Option<&Cell>) -> Option<String> {
   match cell {
      Some(Cell::Text(text)) => Some(text.clone()),
      _ => None,
   }
}

/// Each person's one-to-one DM channel in Discord's cache.
async fn cached_dms() -> HashMap<u64, u64> {
   let query = "SELECT CAST(json_extract(CAST(v AS TEXT), '$.recipient_ids[0]') AS TEXT), \
                json_extract(CAST(v AS TEXT), '$.id') FROM channels \
                WHERE json_extract(CAST(v AS TEXT), '$.type') = 1 \
                AND json_array_length(json_extract(CAST(v AS TEXT), '$.recipient_ids')) = 1";
   let rows = sql(query.to_owned(), Vec::new()).await.map(|rows| rows.rows).unwrap_or_default();
   rows.iter().filter_map(|row| Some((cell_u64(row.first())?, cell_u64(row.get(1))?))).collect()
}

fn load_pins(account: Option<u64>) -> Vec<u64> {
   account
      .and_then(|account| storage::get(&logic::key(account)))
      .map(|json| logic::parse_pins(&json))
      .unwrap_or_default()
}

fn save_pins() {
   let saved = STATE.with_borrow(|state| {
      let account = state.account?;
      Some(storage::set(&logic::key(account), &logic::pins_json(&state.pins)))
   });
   if let Some(Err(err)) = saved {
      log(&format!("could not save the pins: {err:?}"));
      toast("Could not save your pins");
   }
}

async fn reload() {
   let account = current_user();
   let dm_of = cached_dms().await;
   STATE.with_borrow_mut(|state| {
      state.account = account;
      state.pins = load_pins(account);
      state.dm_of = dm_of;
   });
   redraw(None);
   apply_sections();
}

/// Puts the pinned DMs in their own section at the top of the DM list, or
/// takes it away when the setting is off or nothing is pinned.
fn apply_sections() {
   let options = Options::load();
   let (pins, collapsed) =
      STATE.with_borrow(|state| (state.pins.clone(), state.collapsed));
   if !options.section || pins.is_empty() {
      set_dm_list_sections(Vec::new());
      return;
   }
   let shown_ids = if collapsed { Vec::new() } else { pins.clone() };
   set_dm_list_sections(vec![DmSection {
      tag: TOGGLE,
      id: "pinned".to_owned(),
      title: options.section_title.clone(),
      color: None,
      collapsed,
      badge: Some(pins.len().to_string()),
      channel_ids: pins,
      shown_ids,
      rest: false,
   }]);
}

fn redraw(user: Option<u64>) {
   STATE.with_borrow(|state| {
      if let Some(decorator) = &state.decorator {
         decorator.invalidate(user);
      }
   });
}

fn row(label: &str) -> MenuAction {
   MenuAction {
      row:         Choice { label: label.to_owned(), icon: None, danger: false },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   }
}

fn sync(options: &Options) {
   // Old handles go first: a command name is refused as taken while its old handle lives.
   STATE.with_borrow_mut(|state| {
      state.rows.clear();
      state.decorator = None;
      state.command = None;
   });
   let mut rows = Vec::new();
   for (tag, label) in [(PIN, "Pin DM"), (UNPIN, "Unpin DM")] {
      match add_menu_action(tag, MenuTarget::User, &row(label)) {
         Ok(action) => rows.push(action),
         Err(err) => log(&format!("{label}: {}", err.name())),
      }
   }
   let decorator = options.mark.then(|| {
      decorate(DRAW, Decoration::MemberName.name(), 0).map_err(|err| log(&format!("mark: {}", err.name()))).ok()
   });
   let command = options.command.then(|| {
      declare(PINNED, "pinned", "Lists your pinned DMs with a link to each", None, &[])
         .map_err(|err| log(&format!("/pinned: {err:?}")))
         .ok()
   });
   STATE.with_borrow_mut(|state| {
      state.rows = rows;
      state.decorator = decorator.flatten();
      state.command = command.flatten();
   });
}

/// The DM channel with `user`, looking in Discord's cache again when it was not known.
async fn dm_with(user: u64) -> Option<u64> {
   if let Some(channel) = STATE.with_borrow(|state| state.dm_of.get(&user).copied()) {
      return Some(channel);
   }
   let dm_of = cached_dms().await;
   let channel = dm_of.get(&user).copied();
   STATE.with_borrow_mut(|state| state.dm_of = dm_of);
   channel
}

async fn set_pinned(user: u64, pinned: bool) {
   let Some(channel) = dm_with(user).await else {
      toast("You have no DM with them to pin");
      return;
   };
   let changed = STATE.with_borrow_mut(|state| {
      if state.account.is_none() {
         state.account = current_user();
      }
      if pinned { logic::pin(&mut state.pins, channel) } else { logic::unpin(&mut state.pins, channel) }
   });
   if changed {
      save_pins();
      redraw(Some(user));
      toast(if pinned { "DM pinned" } else { "DM unpinned" });
   }
}

/// Pinned DMs with who or what each is, for `/pinned`.
async fn entries() -> Vec<Entry> {
   let pins = STATE.with_borrow(|state| state.pins.clone());
   let list = format!("[{}]", pins.iter().map(|id| format!("\"{id}\"")).collect::<Vec<_>>().join(","));
   let query = "SELECT json_extract(CAST(v AS TEXT), '$.id'), json_extract(CAST(v AS TEXT), '$.type'), \
                CAST(json_extract(CAST(v AS TEXT), '$.recipient_ids[0]') AS TEXT), \
                json_extract(CAST(v AS TEXT), '$.name') FROM channels \
                WHERE json_extract(CAST(v AS TEXT), '$.id') IN (SELECT value FROM json_each(?1))";
   let rows = sql(query.to_owned(), vec![list]).await.map(|rows| rows.rows).unwrap_or_default();
   pins
      .into_iter()
      .map(|channel| {
         let row = rows.iter().find(|row| cell_u64(row.first()) == Some(channel));
         let one_to_one = row.and_then(|row| cell_u64(row.get(1))) == Some(1);
         Entry {
            channel,
            user: if one_to_one { row.and_then(|row| cell_u64(row.get(2))) } else { None },
            name: row.and_then(|row| cell_text(row.get(3))),
         }
      })
      .collect()
}

struct PinDms;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Pin DM and Unpin DM in a person's menu, a pin after pinned DMs' names, and /pinned to open them",
   version: "0.1.0",
   author: "Halo",
)]
impl Plugin for PinDms {
   async fn init() -> Result<(), String> {
      let none = Filter { channel: None, guild: None, author: None };
      let hook = subscribe(CHANNELS, Event::ChannelCreate.name(), none)
         .map_err(|err| format!("CHANNEL_CREATE: {}", err.name()))?;
      STATE.with_borrow_mut(|state| state.hooks = vec![hook]);
      sync(&Options::load());
      reload().await;
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, settings: Options) {
      sync(&settings);
   }

   async fn account_switched(_user: u64) {
      reload().await;
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      let json = payload.json();
      if json.get("type").and_then(|kind| kind.unsigned()) != Some(1) {
         return;
      }
      let recipients = json.get("recipient_ids").or_else(|| json.get("recipients")).map(|list| list.items()).unwrap_or_default();
      let user = recipients.first().and_then(|first| first.unsigned().or_else(|| first.get("id")?.unsigned()));
      if let (Some(user), Some(channel), 1) = (user, payload.id(), recipients.len()) {
         STATE.with_borrow_mut(|state| state.dm_of.insert(user, channel));
      }
   }

   fn render(_tag: u32, user: u64) -> Option<Rendered> {
      let pinned = STATE.with_borrow(|state| state.dm_of.get(&user).is_some_and(|channel| state.pins.contains(channel)));
      if !pinned {
         return None;
      }
      let symbol = Options::load().symbol;
      let text = if symbol.trim().is_empty() { "📌".to_owned() } else { symbol };
      Some(Rendered { pieces: vec![Piece { text, color: None, icons: Vec::new() }], tint: None })
   }

   fn menu_action_visible(tag: u32, _target: MenuTarget, user: u64) -> bool {
      STATE.with_borrow(|state| {
         let Some(channel) = state.dm_of.get(&user) else { return false };
         let pinned = state.pins.contains(channel);
         if tag == PIN { !pinned } else { pinned }
      })
   }

   async fn menu_action(tag: u32, _child: Option<u32>, _target: MenuTarget, user: u64) {
      set_pinned(user, tag == PIN).await;
   }

   async fn command_with(_tag: u32, _arguments: Vec<Argument>, _place: Place) -> Outcome {
      Outcome::Reply(logic::reply(&entries().await))
   }
}
