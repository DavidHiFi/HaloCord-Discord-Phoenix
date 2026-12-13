mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use sunbird::plugin::{
   discord::get,
   discord_write::command,
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::current_user,
   json::{
      Kind,
      Value,
   },
   log::{
      Level,
      write,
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
use sunbird_sdk::Event;

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Mention {
   #[choice(value = "follow", label = "Follow the No Reply Mention plugin if it is enabled")]
   Follow,
   #[choice(value = "enabled", label = "Enabled")]
   Enabled,
   #[choice(value = "disabled", label = "Disabled")]
   Disabled,
}

impl Mention {
   /// Whether a quick reply pings its author. Follow matches the Enabled
   /// choice here: Sunbird has no No Reply Mention plugin to follow yet.
   const fn pings(self) -> bool {
      matches!(self, Self::Follow | Self::Enabled)
   }
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "shouldMention",
      title = "Ping the author by default",
      description = "Whether a quick reply mentions the person replied to",
      default = Mention::Follow
   )]
   mention:               Mention,
   #[setting(
      key = "ignoreBlockedAndIgnored",
      title = "Skip blocked and ignored people",
      description = "Pass over messages by people you blocked or ignored when stepping",
      default = true
   )]
   skip_hidden:           bool,
   #[setting(
      key = "replyUpKeys",
      title = "Older message keys",
      description = "Reply to the next older message. Needs Ctrl or Alt. Empty turns it off",
      default = "ctrl+up"
   )]
   up_keys:               String,
   #[setting(
      key = "replyDownKeys",
      title = "Newer message keys",
      description = "Reply to the next newer message. Needs Ctrl or Alt. Empty turns it off",
      default = "ctrl+down"
   )]
   down_keys:             String,
}

const UP: u32 = 1;
const DOWN: u32 = 2;
const READ: u32 = 100;
/// Discord relationship types for blocked and ignored.
const BLOCKED: u64 = 2;
const IGNORED: u64 = 5;
/// The SEND_MESSAGES permission bit in a channel's permissions.
const SEND_MESSAGES: u64 = 1 << 11;

struct State {
   hooks:   Vec<Subscription>,
   up:      Option<Mounted>,
   down:    Option<Mounted>,
   reply_to: Option<u64>,
   channel: Option<u64>,
   hidden:  Vec<u64>,
   authors: HashMap<u64, u64>,
}

thread_local! {
   static STATE: RefCell<State> = const { RefCell::new(State {
      hooks: Vec::new(),
      up: None,
      down: None,
      reply_to: None,
      channel: None,
      hidden: Vec::new(),
      authors: HashMap::new(),
   }) };
}

fn snowflake(value: &Value) -> Option<u64> {
   value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
}

fn bind(tag: u32, text: &str, held: &mut Option<Mounted>) {
   *held = None;
   if text.trim().is_empty() {
      return;
   }
   let Some(keys) = logic::shortcut(text) else {
      toast(&format!("Quick Reply: \"{text}\" is not a key combination. Use one like ctrl+up"));
      return;
   };
   match add_shortcut(tag, &Shortcut { key: keys.key, ctrl: keys.ctrl, shift: keys.shift, alt: keys.alt }) {
      Ok(mounted) => *held = Some(mounted),
      Err(err) => write(Level::Info, &format!("hc-quick-reply: no keys for {text}: {}", err.name())),
   }
}

fn sync(options: &Options) {
   STATE.with_borrow_mut(|state| {
      let (up_text, down_text) = (options.up_keys.clone(), options.down_keys.clone());
      bind(UP, &up_text, &mut state.up);
      bind(DOWN, &down_text, &mut state.down);
   });
}

/// Seeds the blocked and ignored list from Discord's relationships.
async fn seed_hidden() {
   if let Ok(reply) = get("/users/@me/relationships".to_owned()).await
      && reply.status == 200
      && let Some(list) = Value::parse(&reply.body).filter(|value| value.kind() == Kind::Array)
   {
      let hidden: Vec<u64> = list
         .items()
         .iter()
         .filter(|item| matches!(item.get("type").and_then(|kind| kind.unsigned()), Some(BLOCKED | IGNORED)))
         .filter_map(|item| item.get("id").as_ref().and_then(snowflake))
         .collect();
      STATE.with_borrow_mut(|state| state.hidden = hidden);
   }
}

/// The newest 100 messages of `channel` that a reply can land on,
/// oldest first, each with its author.
async fn candidates(channel: u64, options: &Options) -> Vec<u64> {
   let Ok(reply) = get(format!("/channels/{channel}/messages?limit=100")).await else {
      return Vec::new();
   };
   if reply.status != 200 {
      return Vec::new();
   }
   let Some(list) = Value::parse(&reply.body).filter(|value| value.kind() == Kind::Array) else {
      return Vec::new();
   };
   let hidden = STATE.with_borrow(|state| state.hidden.clone());
   let mut fresh: HashMap<u64, u64> = HashMap::new();
   let mut ids: Vec<u64> = Vec::new();
   for message in list.items().iter().rev() {
      let Some(id) = message.get("id").as_ref().and_then(snowflake) else {
         continue;
      };
      let kind = message.get("type").and_then(|kind| kind.unsigned()).unwrap_or(0);
      let flags = message.get("flags").and_then(|flags| flags.unsigned()).unwrap_or(0);
      let author = message.get("author").and_then(|author| author.get("id")).as_ref().and_then(snowflake);
      if !logic::replyable(kind) || logic::ephemeral(flags) {
         continue;
      }
      if options.skip_hidden && author.is_some_and(|who| hidden.contains(&who)) {
         continue;
      }
      if let (Some(who), Some(id)) = (author, id) {
         fresh.insert(id, who);
      }
      ids.push(id);
   }
   STATE.with_borrow_mut(|state| state.authors = fresh);
   ids
}

/// Whether you may send in `channel`, when Discord's answer says.
async fn may_send(channel: u64) -> bool {
   if let Ok(reply) = get(format!("/channels/{channel}")).await
      && reply.status == 200
      && let Some(json) = Value::parse(&reply.body)
      && let Some(permissions) = json.get("permissions").and_then(|value| value.text()).and_then(|text| text.parse::<u64>().ok())
   {
      return permissions & SEND_MESSAGES != 0;
   }
   true
}

/// Replies to the next message in `up` direction from the current reply.
async fn step(up: bool, place: Place) {
   let Some(channel) = place.channel else {
      return;
   };
   let options = Options::load();
   STATE.with_borrow_mut(|state| {
      if state.channel != Some(channel) {
         state.channel = Some(channel);
         state.reply_to = None;
      }
   });
   if place.guild.is_some() && !may_send(channel).await {
      return;
   }
   let ids = candidates(channel, &options).await;
   if ids.is_empty() {
      let _ = command("set_pending_reply".to_owned(), logic::reply_args(channel, None, false, false)).await;
      STATE.with_borrow_mut(|state| state.reply_to = None);
      return;
   }
   let current = STATE.with_borrow(|state| state.reply_to);
   let Some(target) = logic::next_id(current, &ids, up) else {
      let _ = command("set_pending_reply".to_owned(), logic::reply_args(channel, None, false, false)).await;
      STATE.with_borrow_mut(|state| state.reply_to = None);
      return;
   };
   let author = STATE.with_borrow(|state| state.authors.get(&target).copied());
   let Some(author) = author else {
      return;
   };
   let me = current_user();
   let toggle = place.guild.is_some() && Some(author) != me;
   let args = logic::reply_args(channel, Some((target, author)), options.mention.pings(), toggle);
   match command("set_pending_reply".to_owned(), args).await {
      Ok(_) => {
         STATE.with_borrow_mut(|state| state.reply_to = Some(target));
         let _ = navigate(place.guild, channel, Some(target));
      },
      Err(err) => write(Level::Info, &format!("hc-quick-reply: reply refused ({err})")),
   }
}

struct QuickReply;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, discord_read, discord_write],
   description: "Reply to the next older or newer message with Ctrl+Up and Ctrl+Down",
   version: "0.1.0",
   author: "HaloCord (from Vencord's QuickReply by fawn, Ven and pylix)",
   enabled: false,
)]
impl Plugin for QuickReply {
   async fn init() -> Result<(), String> {
      sync(&Options::load());
      let mut hooks = Vec::new();
      for (tag, event) in [
         (READ, Event::MessageDelete.name()),
         (READ + 1, Event::RelationshipAdd.name()),
         (READ + 2, Event::RelationshipUpdate.name()),
         (READ + 3, Event::RelationshipRemove.name()),
      ] {
         hooks.push(
            subscribe(tag, event, Filter { channel: None, guild: None, author: None })
               .map_err(|err| err.name().to_owned())?,
         );
      }
      STATE.with_borrow_mut(|state| state.hooks = hooks);
      seed_hidden().await;
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::UpKeys | OptionsKey::DownKeys) {
         sync(&settings);
      }
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let json = payload.json();
      match tag {
         READ => {
            if let Some(gone) = json.get("id").as_ref().and_then(snowflake) {
               STATE.with_borrow_mut(|state| {
                  if state.reply_to == Some(gone) {
                     state.reply_to = None;
                  }
               });
            }
         },
         x if (READ + 1..=READ + 3).contains(&x) => {
            let Some(user) = json.get("id").as_ref().and_then(snowflake) else {
               return;
            };
            let hidden = matches!(json.get("type").and_then(|kind| kind.unsigned()), Some(BLOCKED | IGNORED));
            STATE.with_borrow_mut(|state| {
               if hidden && !state.hidden.contains(&user) {
                  state.hidden.push(user);
               }
               if !hidden {
                  state.hidden.retain(|held| *held != user);
               }
            });
         },
         _ => {},
      }
   }

   async fn ui_event(tag: u32, event: UiEvent, place: Place) {
      if !matches!(event, UiEvent::Press) {
         return;
      }
      let place = if place.channel.is_some() { place } else { current_place() };
      match tag {
         UP => step(true, place).await,
         DOWN => step(false, place).await,
         _ => {},
      }
   }
}
