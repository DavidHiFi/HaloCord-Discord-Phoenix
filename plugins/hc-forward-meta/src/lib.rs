mod logic;

use std::{
   cell::RefCell,
   collections::{
      HashMap,
      HashSet,
   },
};

use logic::{
   Forward,
   Shown,
};
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::defer,
   stores::{
      Cell,
      sql,
   },
   ui::{
      Decorator,
      Piece,
      Rendered,
      decorate,
   },
};
use sunbird_sdk::{
   Decoration,
   Event,
};

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum TimeStyle {
   #[choice(value = "f", label = "Date and time")]
   Short,
   #[choice(value = "F", label = "Day, date and time")]
   Long,
   #[choice(value = "d", label = "Date only")]
   Date,
   #[choice(value = "R", label = "How long ago")]
   Relative,
}

impl TimeStyle {
   const fn letter(self) -> char {
      match self {
         Self::Short => 'f',
         Self::Long => 'F',
         Self::Date => 'd',
         Self::Relative => 'R',
      }
   }
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showChannel",
      title = "Show channel",
      description = "Name the channel the message was first sent in",
      default = true
   )]
   channel: bool,
   #[setting(
      key = "showGuild",
      title = "Show server",
      description = "Name the server it came from, or say it came from a DM",
      default = true
   )]
   guild:   bool,
   #[setting(
      key = "showTime",
      title = "Show time",
      description = "Show when the original message was sent",
      default = true
   )]
   time:    bool,
   #[setting(
      key = "timeStyle",
      title = "Time style",
      description = "How the original time is written",
      default = TimeStyle::Short
   )]
   style:   TimeStyle,
   #[setting(
      key = "showLink",
      title = "Show jump link",
      description = "Add a link that opens the original message",
      default = false
   )]
   link:    bool,
   #[setting(
      key = "prefix",
      title = "Label",
      description = "Text at the start of the line. Leave empty for none",
      default = "Forwarded from"
   )]
   prefix:  String,
   #[setting(
      key = "color",
      title = "Text colour",
      description = "Hex colour of the line, like #949BA4. Leave empty for Discord's own",
      default = ""
   )]
   color:   String,
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Line,
   MessageCreate,
   MessageUpdate,
}

#[derive(sunbird_sdk::FromJson)]
struct Reference {
   #[json(rename = "type")]
   kind:       Option<u64>,
   message_id: Option<u64>,
   channel_id: Option<u64>,
   guild_id:   Option<u64>,
}

#[derive(sunbird_sdk::FromJson)]
struct Message {
   message_reference: Option<Reference>,
}

/// Discord's reference type for a forward.
const FORWARD: u64 = 1;

impl Message {
   fn forward(&self) -> Option<Forward> {
      let reference = self.message_reference.as_ref()?;
      if reference.kind != Some(FORWARD) {
         return None;
      }
      Some(Forward {
         guild:   reference.guild_id,
         channel: reference.channel_id?,
         message: reference.message_id?,
      })
   }
}

#[derive(Default)]
struct State {
   /// Each message seen, and where it was forwarded from (`None` for a normal message).
   forwards: HashMap<u64, Option<Forward>>,
   /// Server names read from the cache.
   guilds:   HashMap<u64, String>,
   /// Messages whose cache rows were asked for already.
   read:     HashSet<u64>,
   /// Servers whose names were asked for already.
   asked:    HashSet<u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   static LINE: RefCell<Option<Decorator>> = const { RefCell::new(None) };
   static SUBSCRIPTIONS: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
}

/// Keeps memory flat in long sessions; dropped entries are read again when shown.
const MAX_REMEMBERED: usize = 4000;

fn remember(id: u64, forward: Option<Forward>) {
   STATE.with_borrow_mut(|state| {
      if state.forwards.len() >= MAX_REMEMBERED {
         state.forwards.clear();
         state.read.clear();
      }
      state.forwards.insert(id, forward);
   });
}

async fn first_text(query: &str, key: String) -> Option<String> {
   let rows = sql(query.to_owned(), vec![key]).await.ok()?;
   match rows.rows.into_iter().next()?.into_iter().next()? {
      Cell::Text(text) => Some(text),
      Cell::Blob(bytes) => String::from_utf8(bytes).ok(),
      _ => None,
   }
}

/// Reads message `id` from the client's cache, then the source server's name.
async fn read_cache(id: u64) {
   if !STATE.with_borrow(|state| state.forwards.contains_key(&id)) {
      let query = "SELECT CAST(v AS TEXT) FROM messages WHERE k LIKE ? LIMIT 1";
      let Some(text) = first_text(query, format!("%:{id:020}")).await else {
         return;
      };
      remember(id, Message::parse(&text).and_then(|message| message.forward()));
   }
   let Some(guild) = STATE.with_borrow(|state| {
      let guild = state.forwards.get(&id).copied().flatten()?.guild?;
      (!state.guilds.contains_key(&guild)).then_some(guild)
   }) else {
      return;
   };
   let query = "SELECT COALESCE(json_extract(CAST(v AS TEXT), '$.name'), \
                json_extract(CAST(v AS TEXT), '$.properties.name')) FROM guilds WHERE k = ? LIMIT 1";
   if let Some(name) = first_text(query, format!("{guild:020}")).await {
      STATE.with_borrow_mut(|state| state.guilds.insert(guild, name));
   }
}

fn redraw(id: Option<u64>) {
   LINE.with_borrow(|line| {
      if let Some(line) = line {
         line.invalidate(id);
      }
   });
}

struct ForwardMeta;

#[sunbird_sdk::plugin(
   name: "Forward Details",
   settings: Options,
   tags: Hook,
   grants: [gateway],
   description: "Shows where a forwarded message came from: the channel, the server and when it was first sent",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for ForwardMeta {
   async fn init() -> Result<(), String> {
      let all = Filter {
         channel: None,
         guild:   None,
         author:  None,
      };
      SUBSCRIPTIONS.set(vec![
         subscribe(Hook::MessageCreate.into(), Event::MessageCreate.name(), all)?,
         subscribe(Hook::MessageUpdate.into(), Event::MessageUpdate.name(), all)?,
      ]);
      let line = decorate(Hook::Line.into(), Decoration::MessageContentMarkup.name(), 0)
         .map_err(|err| err.name().to_owned())?;
      LINE.set(Some(line));
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _settings: Options) {
      redraw(None);
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      if matches!(tag, Hook::Line) {
         return;
      }
      let (Some(id), Some(message)) = (payload.id(), Message::from_json(payload.json())) else {
         return;
      };
      // An edit without a reference says nothing about forwarding; keep what we know.
      if matches!(tag, Hook::MessageUpdate) && message.message_reference.is_none() {
         return;
      }
      remember(id, message.forward());
   }

   fn render(_tag: Hook, id: u64) -> Option<Rendered> {
      let (forward, name) = STATE.with_borrow_mut(|state| {
         let Some(known) = state.forwards.get(&id).copied() else {
            if state.read.insert(id) {
               defer(Hook::Line.into(), id);
            }
            return (None, None);
         };
         let name = known.and_then(|forward| state.guilds.get(&forward.guild?).cloned());
         if let Some(forward) = known
            && let Some(guild) = forward.guild
            && name.is_none()
            && state.asked.insert(guild)
         {
            defer(Hook::Line.into(), id);
         }
         (known, name)
      });
      let forward = forward?;
      let options = Options::load();
      let shown = Shown {
         prefix:  &options.prefix,
         guild:   options.guild,
         channel: options.channel,
         time:    options.time,
         style:   options.style.letter(),
         link:    options.link,
      };
      let text = logic::line(forward, name.as_deref(), &shown)?;
      Some(Rendered {
         pieces: vec![Piece {
            text,
            color: logic::color(&options.color),
            icons: Vec::new(),
         }],
         tint:   None,
      })
   }

   async fn deferred(_tag: Hook, id: u64) {
      read_cache(id).await;
      if STATE.with_borrow(|state| state.forwards.get(&id).copied().flatten().is_some()) {
         redraw(Some(id));
      }
   }
}
