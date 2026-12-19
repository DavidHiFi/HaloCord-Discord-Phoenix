//! Pin DMs: pin, unpin and reorder DMs in a person's menu. `/pinned` lists the links in pin
//! order and can change the pin for the open DM or group DM.
//!
//! The main DM list follows Discord's last-message order. The plugin stores its own pin order
//! and leaves channel read state intact.
mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use logic::{
   Entry,
   PinAction,
};
use sunbird::plugin::{
   commands::{
      Argument,
      Command,
      Outcome,
      Parameter,
      ParameterKind,
      Value,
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
      MenuAction,
      MenuTarget,
      Piece,
      Rendered,
      add_menu_action,
      decorate,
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
      description = "/pinned lists links and lets you pin, unpin or reorder DMs and group DMs",
      default = true
   )]
   command: bool,
}

const PIN: u32 = 1;
const UNPIN: u32 = 2;
const DRAW: u32 = 3;
const PINNED: u32 = 4;
const CHANNELS: u32 = 5;
const MOVE_UP: u32 = 6;
const MOVE_DOWN: u32 = 7;

const MENU_ROWS: [(u32, &str, PinAction); 4] = [
   (PIN, "Pin DM", PinAction::Pin),
   (UNPIN, "Unpin DM", PinAction::Unpin),
   (MOVE_UP, "Move pinned DM up", PinAction::Up),
   (MOVE_DOWN, "Move pinned DM down", PinAction::Down),
];

fn action_for_menu_tag(tag: u32) -> Option<PinAction> {
   MENU_ROWS.iter().find_map(|&(id, _, action)| (id == tag).then_some(action))
}

#[derive(Default)]
struct State {
   account:   Option<u64>,
   /// Pinned DM channel IDs in the order shown by `/pinned`.
   pins:      Vec<u64>,
   /// The one-to-one DM channel with each person, from Discord's cache.
   dm_of:     HashMap<u64, u64>,
   rows:      Vec<Action>,
   command:   Option<Command>,
   decorator: Option<Decorator>,
   hooks:     Vec<Subscription>,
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

async fn reload() {
   let account = current_user();
   let dm_of = cached_dms().await;
   if current_user() != account {
      return;
   }
   STATE.with_borrow_mut(|state| {
      state.account = account;
      state.pins = load_pins(account);
      state.dm_of = dm_of;
   });
   redraw(None);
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
   for (tag, label, _) in MENU_ROWS {
      match add_menu_action(tag, MenuTarget::User, &row(label)) {
         Ok(action) => rows.push(action),
         Err(err) => log(&format!("{label}: {}", err.name())),
      }
   }
   let decorator = options.mark.then(|| {
      decorate(DRAW, Decoration::MemberName.name(), 0).map_err(|err| log(&format!("mark: {}", err.name()))).ok()
   });
   let command = options.command.then(|| {
      let action = Parameter {
         name: "action".to_owned(),
         description: "Pin, unpin, up or down for this DM. Leave blank to list pins.".to_owned(),
         kind: ParameterKind::Text,
         required: false,
      };
      declare(
         PINNED, "pinned", "Lists your pinned DMs or changes the pin for this DM", None, &[action],
      )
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
async fn dm_with(user: u64, account: u64) -> Option<u64> {
   if let Some(channel) = STATE.with_borrow(|state| state.dm_of.get(&user).copied()) {
      return Some(channel);
   }
   let dm_of = cached_dms().await;
   if current_user() != Some(account) {
      return None;
   }
   let channel = dm_of.get(&user).copied();
   STATE.with_borrow_mut(|state| state.dm_of = dm_of);
   channel
}

/// Writes a new order before publishing it to the menus and decorator.
fn change_pin(account: u64, channel: u64, user: Option<u64>, action: PinAction) -> &'static str {
   let Some(mut pins) = STATE.with_borrow(|state| {
      (state.account == Some(account) && current_user() == Some(account)).then(|| state.pins.clone())
   }) else {
      return "Your account changed. Try again.";
   };
   if !action.apply(&mut pins, channel) {
      return match action {
         PinAction::Pin => "This DM is already pinned.",
         PinAction::Unpin => "This DM is already unpinned.",
         PinAction::Up | PinAction::Down => "This DM cannot move any further in that direction.",
      };
   }
   if let Err(err) = storage::set(&logic::key(account), &logic::pins_json(&pins)) {
      log(&format!("could not save the pins: {err:?}"));
      return "Could not save your pins.";
   }
   STATE.with_borrow_mut(|state| state.pins = pins);
   if matches!(action, PinAction::Pin | PinAction::Unpin) && user.is_some() {
      redraw(user);
   }
   match action {
      PinAction::Pin => "DM pinned",
      PinAction::Unpin => "DM unpinned",
      PinAction::Up => "Pinned DM moved up",
      PinAction::Down => "Pinned DM moved down",
   }
}

/// A group DM has no single recipient to look up in the user's menu.
async fn change_open_dm(place: Place, action: PinAction) -> &'static str {
   let Some(account) = current_user() else { return "Sign in to change your pins." };
   let Some(channel) = place.channel else { return "Open a DM or group DM to change its pin." };
   let query = "SELECT json_extract(CAST(v AS TEXT), '$.type'), \
                CAST(json_extract(CAST(v AS TEXT), '$.recipient_ids[0]') AS TEXT) \
                FROM channels WHERE k = ?1";
   let Ok(result) = sql(query.to_owned(), vec![format!("{channel:020}")]).await else {
      return "Could not look up this DM.";
   };
   let row = result.rows.first();
   let kind = cell_u64(row.and_then(|row| row.first()));
   if !logic::is_dm(kind) {
      return "Open a DM or group DM to change its pin.";
   }
   let user = if kind == Some(1) { cell_u64(row.and_then(|row| row.get(1))) } else { None };
   change_pin(account, channel, user, action)
}

/// Pinned DMs with who or what each is, for `/pinned`.
async fn entries() -> Vec<Entry> {
   let pins = STATE.with_borrow(|state| state.pins.clone());
   let list = format!("[{}]", pins.iter().map(|id| format!("\"{id}\"")).collect::<Vec<_>>().join(","));
   let query = "SELECT json_extract(CAST(v AS TEXT), '$.id'), json_extract(CAST(v AS TEXT), '$.type'), \
                CAST(json_extract(CAST(v AS TEXT), '$.recipient_ids[0]') AS TEXT), \
                json_extract(CAST(v AS TEXT), '$.name') FROM channels \
                WHERE CAST(json_extract(CAST(v AS TEXT), '$.id') AS TEXT) IN (SELECT value FROM json_each(?1))";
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
   description: "Pin and reorder DMs and group DMs, and use /pinned to open them",
   version: "0.2.0",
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
      let Some(action) = action_for_menu_tag(tag) else { return false };
      STATE.with_borrow(|state| {
         let Some(channel) = state.dm_of.get(&user) else { return false };
         action.available(&state.pins, *channel)
      })
   }

   async fn menu_action(tag: u32, _child: Option<u32>, _target: MenuTarget, user: u64) {
      let (Some(action), Some(account)) = (action_for_menu_tag(tag), current_user()) else { return };
      let Some(channel) = dm_with(user, account).await else {
         toast("You have no DM with them to pin");
         return;
      };
      toast(change_pin(account, channel, Some(user), action));
   }

   async fn command_with(_tag: u32, arguments: Vec<Argument>, place: Place) -> Outcome {
      let result = match arguments.first() {
         None => logic::reply(&entries().await),
         Some(argument) => {
            let action = match &argument.value {
               Value::Text(action) => PinAction::parse(action),
               _ => None,
            };
            match action {
               Some(action) => change_open_dm(place, action).await.to_owned(),
               None => "Choose pin, unpin, up or down. Leave action blank to list pins.".to_owned(),
            }
         },
      };
      Outcome::Reply(result)
   }
}
