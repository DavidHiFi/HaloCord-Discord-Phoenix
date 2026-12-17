mod logic;
mod tracker;

use std::{
   cell::{
      Cell,
      RefCell,
   },
   collections::{
      HashMap,
      HashSet,
   },
};

use exports::sunbird::plugin::ui_handler::Event;
use logic::{
   Overwrite,
   Person,
   Rules,
   Server,
   Servers,
};
use sunbird::plugin::{
   discord_write::command,
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      now,
      sleep,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   stores::{
      Cell as Field,
      sql,
   },
   types::{
      Icon,
      Place,
   },
   ui::{
      Button,
      ButtonStyle,
      Component,
      Mounted,
      Node,
      Shortcut,
      add_shortcut,
      mount,
      navigate,
      toast,
   },
   voice,
};
use sunbird_sdk::Slot;
use tracker::{
   EVENTS,
   Tracker,
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Operation {
   #[choice(value = "<", label = "More than")]
   More,
   #[choice(value = ">", label = "Less than")]
   Less,
   #[choice(value = "==", label = "Equal to")]
   Equal,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "button", title = "Button by your name", description = "Show the Random Voice button next to mute and deafen", default = true)]
   button:            bool,
   #[setting(key = "keybindEnabled", title = "Use the shortcut", description = "Join a random voice channel with the shortcut below", default = false)]
   keybind_enabled:   bool,
   #[setting(key = "keybind", title = "Shortcut", description = "Keybind to trigger the Random Voice button. Needs Ctrl or Alt", default = "Control+Shift+R")]
   keybind:           String,
   #[setting(key = "servers", title = "Servers", description = "Server IDs to pick from, split by commas. Empty picks from every server", default = "")]
   servers:           String,
   #[setting(key = "userAmountOperation", title = "User amount", description = "Select an operation for the amounts of users", default = Operation::More)]
   people_operation:  Operation,
   #[setting(key = "userAmount", title = "Amount of users", description = "Select amount of users, 0 to 15", default = 3.0)]
   people:            f64,
   #[setting(key = "spacesLeftOperation", title = "Spaces left", description = "Select an operation for the maximum amounts of users", default = Operation::More)]
   spaces_operation:  Operation,
   #[setting(key = "spacesLeft", title = "Amount of spaces left", description = "Select amount of max users, 0 to 15. A channel with no limit counts as 99 places", default = 3.0)]
   spaces:            f64,
   #[setting(key = "vcLimitOperation", title = "Voice limit", description = "Select an operation for the voice channel's user limit", default = Operation::More)]
   limit_operation:   Operation,
   #[setting(key = "vcLimit", title = "Voice channel limit", description = "Select a voice-channel limit, 1 to 15", default = 5.0)]
   limit:             f64,
   #[setting(key = "mute", title = "Muted", description = "Searches for users who are muted", default = false)]
   mute:              bool,
   #[setting(key = "deafen", title = "Deafened", description = "Searches for users who are deafened", default = false)]
   deafen:            bool,
   #[setting(key = "video", title = "Camera", description = "Searches for users with their video on", default = false)]
   video:             bool,
   #[setting(key = "stream", title = "Stream", description = "Searches for users who are streaming", default = false)]
   stream:            bool,
   #[setting(key = "includeStates", title = "Include filters", description = "Only channels where someone matches every state ticked above", default = false)]
   include_states:    bool,
   #[setting(key = "avoidStates", title = "Avoid filters", description = "Skip channels where someone matches every state ticked above", default = false)]
   avoid_states:      bool,
   #[setting(key = "selfMute", title = "Auto mute", description = "Automatically mutes your mic when joining a voice channel", default = false)]
   self_mute:         bool,
   #[setting(key = "selfDeafen", title = "Auto deafen", description = "Automatically deafens you when joining a voice channel", default = false)]
   self_deafen:       bool,
   #[setting(key = "autoCamera", title = "Auto camera", description = "Automatically turns on camera", default = false)]
   auto_camera:       bool,
   #[setting(key = "autoStream", title = "Auto stream", description = "Automatically turns on stream", default = false)]
   auto_stream:       bool,
   #[setting(key = "leaveEmpty", title = "Leave when empty", description = "Finds a random call when the voice chat is empty", default = false)]
   leave_empty:       bool,
   #[setting(key = "autoNavigate", title = "Auto navigate", description = "Automatically navigates to the voice channel", default = false)]
   auto_navigate:     bool,
   #[setting(key = "prioritizeFriends", title = "Prioritize friends", description = "Prefer channels with your friends in them when possible", default = false)]
   friends_first:     bool,
   #[setting(key = "avoidStages", title = "Avoid stage", description = "Avoids joining stage voice channels", default = false)]
   avoid_stages:      bool,
   #[setting(key = "avoidAfk", title = "Avoid AFK", description = "Avoids joining AFK voice channels", default = false)]
   avoid_afk:         bool,
}

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M19,9H14a5.006,5.006,0,0,0-5,5v5a5.006,5.006,0,0,0,5,5h5a5.006,5.006,0,0,0,5-5V14A5.006,5.006,0,0,0,19,9Zm-5,6a1,1,0,1,1,1-1A1,1,0,0,1,14,15Zm5,5a1,1,0,1,1,1-1A1,1,0,0,1,19,20ZM15.6,5,12.069,1.462A5.006,5.006,0,0,0,5,1.462L1.462,5a5.006,5.006,0,0,0,0,7.071L5,15.6a4.961,4.961,0,0,0,2,1.223V14a7.008,7.008,0,0,1,7-7h2.827A4.961,4.961,0,0,0,15.6,5ZM5,10A1,1,0,1,1,6,9,1,1,0,0,1,5,10ZM9,6a1,1,0,1,1,1-1A1,1,0,0,1,9,6Z"/></svg>"#;

const PRESS: u32 = 1;
/// Gateway hooks are `READ + index` into `EVENTS`.
const READ: u32 = 100;
/// Rows asked of Discord's store at once.
const BATCH: usize = 50;
const STAGE: i64 = 13;
/// How often, and how many times, to look whether the join went through.
const JOIN_WAIT_MS: u32 = 100;
const JOIN_TRIES: u32 = 40;

#[derive(Default)]
struct State {
   tracker:  Tracker,
   hooks:    Vec<Subscription>,
   button:   Option<Mounted>,
   shortcut: Option<Mounted>,
}

/// A voice channel with people in it.
struct Room {
   guild:   u64,
   channel: u64,
   people:  Vec<Person>,
   friend:  bool,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   /// A pick is running, so a second press or an emptying channel does not start another.
   static BUSY: Cell<bool> = const { Cell::new(false) };
   static LEAVE_EMPTY: Cell<bool> = const { Cell::new(false) };
}

fn whole(value: f64) -> u64 {
   if value.is_finite() && value > 0.0 { value.min(10_000.0) as u64 } else { 0 }
}

const fn operation(value: Operation) -> logic::Operation {
   match value {
      Operation::More => logic::Operation::More,
      Operation::Less => logic::Operation::Less,
      Operation::Equal => logic::Operation::Equal,
   }
}

fn rules(options: &Options) -> Rules {
   Rules {
      people:         (operation(options.people_operation), whole(options.people)),
      spaces:         (operation(options.spaces_operation), whole(options.spaces)),
      limit:          (operation(options.limit_operation), whole(options.limit)),
      wanted:         Person {
         mute:   options.mute,
         deafen: options.deafen,
         video:  options.video,
         stream: options.stream,
      },
      include_states: options.include_states,
      avoid_states:   options.avoid_states,
   }
}

fn place(options: &Options) {
   LEAVE_EMPTY.set(options.leave_empty);
   let button = options
      .button
      .then(|| {
         Node::create(PRESS, &Component::Button(Button {
            label:    "Random Voice".to_owned(),
            icon:     Some(Icon::Svg(ICON.to_owned())),
            style:    ButtonStyle::Icon,
            active:   false,
            disabled: false,
         }))
         .and_then(|node| mount(Slot::AccountActions.name(), &node))
         .inspect_err(|err| write(Level::Info, &format!("hc-random-voice: no button: {}", err.name())))
         .ok()
      })
      .flatten();
   let keys = options.keybind_enabled.then(|| logic::parse_keys(&options.keybind)).flatten();
   // The old shortcut goes first, so the same keys can be taken again.
   STATE.with_borrow_mut(|state| state.shortcut = None);
   let shortcut = keys.and_then(|(key, ctrl, shift, alt)| {
      add_shortcut(PRESS, &Shortcut { key, ctrl, shift, alt })
         .inspect_err(|err| write(Level::Info, &format!("hc-random-voice: no shortcut: {}", err.name())))
         .ok()
   });
   STATE.with_borrow_mut(|state| {
      state.button = button;
      state.shortcut = shortcut;
   });
}

fn text(field: Option<&Field>) -> Option<&str> {
   match field {
      Some(Field::Text(text)) => Some(text),
      _ => None,
   }
}

fn number(json: &Value, key: &str) -> Option<u64> {
   let value = json.get(key)?;
   value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
}

/// Runs a store query, with nothing found when the store refuses it.
async fn rows(query: String, args: Vec<String>) -> Vec<Vec<Field>> {
   match sql(query, args).await {
      Ok(rows) => rows.rows,
      Err(err) => {
         write(Level::Info, &format!("hc-random-voice: the store said {err}"));
         Vec::new()
      },
   }
}

async fn friends() -> HashSet<u64> {
   let query = "SELECT CAST(v AS TEXT) FROM relationships".to_owned();
   rows(query, Vec::new())
      .await
      .iter()
      .filter_map(|row| Value::parse(text(row.first())?))
      .filter(|json| number(json, "type") == Some(1))
      .filter_map(|json| number(&json, "user_id").or_else(|| number(&json, "id")))
      .collect()
}

async fn load_server(guild: u64, me: u64) -> Option<Server> {
   let found = rows("SELECT CAST(v AS TEXT) FROM guilds WHERE k = ?".to_owned(), vec![format!("{guild:020}")]).await;
   let json = Value::parse(text(found.first()?.first())?)?;
   let properties = json.get("properties");
   let about = |key: &str| properties.as_ref().and_then(|all| number(all, key)).or_else(|| number(&json, key));
   let roles = json
      .get("roles")
      .map(|list| list.items())
      .unwrap_or_default()
      .iter()
      .filter_map(|role| Some((number(role, "id")?, number(role, "permissions").unwrap_or(0))))
      .collect();
   let member = rows(
      "SELECT json_extract(CAST(v AS TEXT), '$.roles') FROM members WHERE k = ?".to_owned(),
      vec![format!("{guild:020}:{me:020}")],
   )
   .await;
   let my_roles = member
      .first()
      .and_then(|row| Value::parse(text(row.first())?))
      .map(|list| list.items().iter().filter_map(|id| id.text()?.parse().ok()).collect())
      .unwrap_or_default();
   Some(Server { owner: about("owner_id"), afk: about("afk_channel_id"), my_roles, roles })
}

fn overwrites(channel: &Value) -> Vec<Overwrite> {
   channel
      .get("permission_overwrites")
      .map(|list| list.items())
      .unwrap_or_default()
      .iter()
      .filter_map(|over| {
         Some(Overwrite {
            id:    number(over, "id")?,
            kind:  number(over, "type").unwrap_or(0),
            allow: number(over, "allow").unwrap_or(0),
            deny:  number(over, "deny").unwrap_or(0),
         })
      })
      .collect()
}

/// Every voice channel with people in it on a server that counts, apart from the one you are in.
fn occupied(servers: &Servers, friends: &HashSet<u64>, me: u64) -> Vec<Room> {
   STATE.with_borrow(|state| {
      let tracker = &state.tracker;
      tracker
         .rooms
         .iter()
         .filter(|(_, room)| servers.has(room.guild))
         .filter_map(|(channel, room)| {
            let users = tracker.seats.users(*channel);
            if users.is_empty() || users.contains(&me) {
               return None;
            }
            let people = users
               .iter()
               .filter_map(|user| tracker.seats.find(*user))
               .map(|(_, seat)| Person {
                  mute:   seat.self_mute,
                  deafen: seat.self_deaf,
                  video:  seat.video,
                  stream: seat.stream,
               })
               .collect();
            Some(Room {
               guild: room.guild,
               channel: *channel,
               people,
               friend: users.iter().any(|user| friends.contains(user)),
            })
         })
         .collect()
   })
}

/// The first of `rooms` you may join that fits the settings.
async fn first_fit(rooms: &[Room], options: &Options, me: u64) -> Option<(u64, u64)> {
   let rules = rules(options);
   let mut servers: HashMap<u64, Option<Server>> = HashMap::new();
   for batch in rooms.chunks(BATCH) {
      let marks = vec!["?"; batch.len()].join(",");
      let keys = batch.iter().map(|room| format!("{:020}:{:020}", room.guild, room.channel)).collect();
      let found = rows(format!("SELECT CAST(v AS TEXT) FROM channels WHERE k IN ({marks})"), keys).await;
      let channels: HashMap<u64, Value> = found
         .iter()
         .filter_map(|row| Value::parse(text(row.first())?))
         .filter_map(|json| Some((number(&json, "id")?, json)))
         .collect();
      for room in batch {
         let Some(channel) = channels.get(&room.channel) else {
            continue;
         };
         let stage = channel.get("type").and_then(|kind| kind.integer()) == Some(STAGE);
         if (options.avoid_stages && stage)
            || !logic::fits(&room.people, number(channel, "user_limit").unwrap_or(0), &rules)
         {
            continue;
         }
         if !servers.contains_key(&room.guild) {
            let server = load_server(room.guild, me).await;
            servers.insert(room.guild, server);
         }
         let Some(server) = servers.get(&room.guild).and_then(Option::as_ref) else {
            continue;
         };
         if (options.avoid_afk && server.afk == Some(room.channel))
            || !logic::may_connect(me, room.guild, server, &overwrites(channel))
         {
            continue;
         }
         return Some((room.guild, room.channel));
      }
   }
   None
}

async fn jump() {
   let options = Options::load();
   let Some(me) = current_user() else {
      return;
   };
   let friends = if options.friends_first { friends().await } else { HashSet::new() };
   let mut rooms = occupied(&Servers::parse(&options.servers), &friends, me);
   rooms.sort_unstable_by_key(|room| room.channel);
   logic::shuffle(&mut rooms, now());
   // Channels with a friend go first and keep their random order.
   rooms.sort_by_key(|room| !room.friend);
   let Some((guild, channel)) = first_fit(&rooms, &options, me).await else {
      toast("Failed to find a voice channel.");
      return;
   };
   if let Err(err) = voice::join(Some(guild), channel).await {
      write(Level::Info, &format!("hc-random-voice: {}", err.name()));
      toast("Voice channel is unavailable.");
      return;
   }
   if options.auto_navigate {
      let _ = navigate(Some(guild), channel, None);
   }
   if options.self_mute || options.self_deafen || options.auto_camera || options.auto_stream {
      after_join(channel, &options).await;
   }
}

/// Waits to be in `channel`, then does what the Join settings ask for.
async fn after_join(channel: u64, options: &Options) {
   for _ in 0..JOIN_TRIES {
      let Ok(state) = voice::state().await else {
         sleep(JOIN_WAIT_MS).await;
         continue;
      };
      if !state.connected || state.channel != Some(channel) {
         sleep(JOIN_WAIT_MS).await;
         continue;
      }
      let mut refused = Vec::new();
      if options.self_mute && !state.self_mute && voice::set_self_mute(true).await.is_err() {
         refused.push("mute you");
      }
      if options.self_deafen && !state.self_deaf && voice::set_self_deaf(true).await.is_err() {
         refused.push("deafen you");
      }
      if options.auto_camera && voice::set_camera(true).await.is_err() {
         refused.push("turn on your camera");
      }
      if options.auto_stream
         && let Err(err) = command("start_stream".to_owned(), "{}".to_owned()).await
      {
         write(Level::Info, &format!("hc-random-voice: no stream: {err}"));
         refused.push("start your stream");
      }
      if !refused.is_empty() {
         toast(&format!("Random Voice could not {}.", refused.join(" or ")));
      }
      return;
   }
}

async fn jump_once() {
   if BUSY.replace(true) {
      return;
   }
   jump().await;
   BUSY.set(false);
}

struct RandomVoice;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, voice, discord_write],
   description: "Adds a button near mute to join a random voice channel.",
   version: "0.2.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for RandomVoice {
   async fn init() -> Result<(), String> {
      let mut hooks = Vec::with_capacity(EVENTS.len());
      for (index, event) in (0u32..).zip(EVENTS) {
         let hook = subscribe(READ + index, event, Filter { channel: None, guild: None, author: None })
            .map_err(|err| err.name().to_owned())?;
         hooks.push(hook);
      }
      STATE.with_borrow_mut(|state| state.hooks = hooks);
      place(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      place(&options);
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag == PRESS && matches!(event, Event::Press) {
         jump_once().await;
      }
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let Some(index) = tag.checked_sub(READ) else {
         return;
      };
      let json = payload.json();
      let emptied = STATE.with_borrow_mut(|state| {
         let moved = state.tracker.read(index as usize, &json);
         if !LEAVE_EMPTY.get() || moved.is_empty() {
            return false;
         }
         let Some((me, mine)) = current_user().and_then(|me| Some((me, state.tracker.seats.find(me)?.1.channel)))
         else {
            return false;
         };
         let joined = moved.iter().any(|one| {
            one.user == me
               && one.new.is_some_and(|seat| seat.channel == mine)
               && one.old.is_none_or(|seat| seat.channel != mine)
         });
         let touched = moved.iter().any(|one| {
            one.user == me
               || one.old.is_some_and(|seat| seat.channel == mine)
               || one.new.is_some_and(|seat| seat.channel == mine)
         });
         touched && !joined && state.tracker.seats.users(mine).iter().all(|user| *user == me)
      });
      if emptied {
         jump_once().await;
      }
   }
}
