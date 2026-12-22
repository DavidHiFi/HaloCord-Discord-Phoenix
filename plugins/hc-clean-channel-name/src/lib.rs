mod logic;

use std::{
   cell::RefCell,
   collections::BTreeMap,
};

use logic::Steps;
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      defer,
      sleep,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   rewrite::{
      LocalOverride,
      rename_channel,
   },
   settings,
   stores::{
      Cell,
      sql,
   },
   ui::{
      Action,
      Choice,
      MenuTarget,
      MessageAction,
      add_menu_action,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
#[expect(clippy::struct_excessive_bools, reason = "one switch per setting")]
struct Options {
   #[setting(
      key = "ignoredChannels",
      title = "Channels left as they are",
      description = "Channel ids, split by commas. Keep Original Name in a channel's menu fills this in",
      default = ""
   )]
   ignored:    String,
   #[setting(
      key = "emoji",
      title = "Remove emojis",
      description = "Take emojis out of channel names",
      default = true
   )]
   emoji:      bool,
   #[setting(
      key = "symbols",
      title = "Turn symbols into dashes",
      description = "Swap bars, dots and other symbols for a dash, or a space in voice channels and categories",
      default = true
   )]
   symbols:    bool,
   #[setting(
      key = "fonts",
      title = "Plain letters",
      description = "Turn fancy letters like 𝐛𝐨𝐥𝐝, ｗｉｄｅ and ⓒⓘⓡⓒⓛⓔⓓ ones into plain letters",
      default = true
   )]
   fonts:      bool,
   #[setting(
      key = "smallCaps",
      title = "Small capitals",
      description = "Turn small capitals like ᴄʜᴀᴛ into plain lower case",
      default = true
   )]
   small_caps: bool,
   #[setting(
      key = "categories",
      title = "Clean categories",
      description = "Clean category names too",
      default = true
   )]
   categories: bool,
   #[setting(
      key = "voice",
      title = "Clean voice channels",
      description = "Clean voice and stage channel names too",
      default = true
   )]
   voice:      bool,
   #[setting(
      key = "threads",
      title = "Clean threads",
      description = "Clean thread and forum post names too",
      default = false
   )]
   threads:    bool,
   #[setting(
      key = "menu",
      title = "Menu row",
      description = "Add Keep Original Name and Clean This Name to a channel's right-click menu",
      default = true
   )]
   menu:       bool,
}

impl Options {
   const fn steps(&self) -> Steps {
      Steps {
         fonts:      self.fonts,
         small_caps: self.small_caps,
         emoji:      self.emoji,
         symbols:    self.symbols,
      }
   }

   /// Whether a channel of Discord's type `kind` is cleaned.
   const fn covers(&self, kind: u64) -> bool {
      match kind {
         4 => self.categories,
         2 | 13 => self.voice,
         10..=12 => self.threads,
         _ => true,
      }
   }
}

const APPLY: u32 = 0;
const KEEP: u32 = 1;
const CLEAN: u32 = 2;
const EVENTS: &[&str] = &["CHANNEL_CREATE", "CHANNEL_UPDATE", "THREAD_CREATE", "THREAD_UPDATE", "GUILD_CREATE"];

#[derive(Default)]
struct State {
   /// Names on screen now, with the handles that keep them there.
   shown: BTreeMap<u64, (String, LocalOverride)>,
   /// Each channel's real name and type, as the cache and the gateway last gave them.
   known: BTreeMap<u64, (String, u64)>,
   rows:  Vec<Action>,
   hooks: Vec<Subscription>,
   run:   u64,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn log(text: &str) {
   write(Level::Info, &format!("hc-clean-channel-name: {text}"));
}

fn rows(wanted: bool) -> Vec<Action> {
   if !wanted {
      return Vec::new();
   }
   [(KEEP, "Keep Original Name"), (CLEAN, "Clean This Name")]
      .into_iter()
      .filter_map(|(tag, label)| {
         let row = MessageAction {
            row:         Choice {
               label:  label.to_owned(),
               icon:   None,
               danger: false,
            },
            priority:    0,
            conditional: true,
            children:    Vec::new(),
         };
         add_menu_action(tag, MenuTarget::Channel, &row).inspect_err(|err| log(&format!("no menu row: {}", err.name()))).ok()
      })
      .collect()
}

fn cell_text(cell: Option<&Cell>) -> Option<String> {
   match cell {
      Some(Cell::Text(text)) => Some(text.clone()),
      Some(Cell::Integer(n)) => Some(n.to_string()),
      _ => None,
   }
}

fn cell_number(cell: Option<&Cell>) -> Option<u64> {
   match cell {
      Some(Cell::Integer(n)) => u64::try_from(*n).ok(),
      Some(Cell::Text(text)) => text.parse().ok(),
      _ => None,
   }
}

/// Every channel and thread the cache holds, with its real name and type.
async fn load_cache() {
   let query = "SELECT json_extract(CAST(v AS TEXT), '$.id'), json_extract(CAST(v AS TEXT), '$.name'), \
                json_extract(CAST(v AS TEXT), '$.type') FROM channels";
   let rows = match sql(query.to_owned(), Vec::new()).await {
      Ok(rows) => rows.rows,
      Err(err) => {
         log(&format!("could not read the channel cache: {err}"));
         return;
      },
   };
   STATE.with_borrow_mut(|state| {
      for row in rows {
         let (Some(id), Some(name)) = (cell_number(row.first()), cell_text(row.get(1))) else {
            continue;
         };
         state.known.insert(id, (name, cell_number(row.get(2)).unwrap_or(0)));
      }
   });
}

fn remember(channel: &Value) {
   let id = channel.get("id").and_then(|id| id.text()).and_then(|id| id.parse::<u64>().ok());
   let name = channel.get("name").and_then(|name| name.text());
   if let (Some(id), Some(name)) = (id, name) {
      let kind = channel.get("type").and_then(|kind| kind.unsigned()).unwrap_or(0);
      STATE.with_borrow_mut(|state| {
         state.known.insert(id, (name, kind));
      });
   }
}

fn start_apply() {
   let run = STATE.with_borrow_mut(|state| {
      state.run += 1;
      state.run
   });
   defer(APPLY, run);
}

/// The clean name each covered channel should show, leaving out the ignored ones.
fn wanted(options: &Options) -> BTreeMap<u64, String> {
   let ignored = logic::ids(&options.ignored);
   let steps = options.steps();
   STATE.with_borrow(|state| {
      state
         .known
         .iter()
         .filter(|(id, (_, kind))| options.covers(*kind) && !ignored.contains(id))
         .filter_map(|(id, (name, kind))| {
            let clean = logic::clean(name, *kind, steps);
            (clean != *name).then_some((*id, clean))
         })
         .collect()
   })
}

/// Brings the names on screen in line with the settings.
async fn apply(run: u64) {
   let wanted = wanted(&Options::load());
   let show: Vec<(u64, String)> = STATE.with_borrow_mut(|state| {
      state.shown.retain(|id, (name, _)| wanted.get(id) == Some(name));
      wanted.into_iter().filter(|(id, _)| !state.shown.contains_key(id)).collect()
   });
   for (at, (channel, name)) in show.into_iter().enumerate() {
      if STATE.with_borrow(|state| state.run != run) {
         return;
      }
      match rename_channel(channel, name.clone()).await {
         Ok(handle) => STATE.with_borrow_mut(|state| {
            state.shown.insert(channel, (name, handle));
         }),
         Err(err) => log(&format!("could not rename {channel}: {err}")),
      }
      if at % 200 == 199 {
         sleep(1).await;
      }
   }
}

fn hooks() -> Vec<Subscription> {
   let filter = || Filter { channel: None, guild: None, author: None };
   EVENTS
      .iter()
      .enumerate()
      .filter_map(|(tag, event)| {
         subscribe(tag as u32, event, filter()).inspect_err(|err| log(&format!("no {event}: {err:?}"))).ok()
      })
      .collect()
}

fn toggle(channel: u64) -> &'static str {
   let options = Options::load();
   let list = logic::toggle(&options.ignored, channel);
   let now_kept = logic::ids(&list).contains(&channel);
   settings::set("ignoredChannels", &settings::Value::Text(list));
   start_apply();
   if now_kept { "This channel keeps its original name" } else { "This channel's name is cleaned again" }
}

struct CleanChannelName;

#[sunbird_sdk::plugin(
   settings: Options,
   grants: [gateway, rewrite],
   description: "Takes emojis, symbols and fancy letters out of channel names, for you only",
   version: "0.1.0",
   author: "Halo (from Equicord's CleanChannelName)",
   enabled: false,
)]
impl Plugin for CleanChannelName {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      let rows = rows(options.menu);
      let hooks = hooks();
      STATE.with_borrow_mut(|state| {
         state.rows = rows;
         state.hooks = hooks;
      });
      load_cache().await;
      start_apply();
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::Menu) {
         STATE.with_borrow_mut(|state| state.rows = Vec::new());
         let rows = rows(options.menu);
         STATE.with_borrow_mut(|state| state.rows = rows);
      } else {
         start_apply();
      }
   }

   async fn deferred(_tag: u32, run: u64) {
      apply(run).await;
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      let json = payload.json();
      if payload.event() == "GUILD_CREATE" {
         for list in ["channels", "threads"] {
            for channel in json.get(list).map(|list| list.items()).unwrap_or_default() {
               remember(&channel);
            }
         }
      } else {
         remember(&json);
      }
      start_apply();
   }

   fn menu_action_visible(tag: u32, _target: MenuTarget, id: u64) -> bool {
      let ignored = logic::ids(&Options::load().ignored).contains(&id);
      match tag {
         KEEP => STATE.with_borrow(|state| state.shown.contains_key(&id)),
         CLEAN => ignored,
         _ => false,
      }
   }

   async fn menu_action(_tag: u32, _child: Option<u32>, _target: MenuTarget, id: u64) {
      toast(toggle(id));
   }
}
