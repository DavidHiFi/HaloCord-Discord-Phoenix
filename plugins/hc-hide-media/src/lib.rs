mod logic;

use std::{
   cell::RefCell,
   collections::{
      HashMap,
      HashSet,
      VecDeque,
   },
};

use exports::sunbird::plugin::rewrite_handler::Verdict;
use sunbird::plugin::{
   discord::{
      Interceptor,
      Method,
      Request,
      Response,
      Route,
      get,
   },
   discord_write::intercept_responses,
   entities::{
      Body,
      Message,
   },
   gateway::{
      Filter,
      Payload,
      Subscription,
   },
   json::Value,
   rewrite::{
      enqueue,
      intercept,
   },
   storage,
   ui::{
      Action,
      Choice,
      Decorator,
      MessageAction,
      Piece,
      Rendered,
      add_message_action,
      decorate,
      toast,
   },
};
use sunbird_sdk::{
   Api,
   Decoration,
   Event,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "hideFiles", title = "Hide files", description = "Hidden messages lose their pictures, videos and other files", default = true)]
   files:       bool,
   #[setting(key = "hideEmbeds", title = "Hide embeds", description = "Hidden messages lose their link previews and embeds", default = true)]
   embeds:      bool,
   #[setting(key = "hideStickers", title = "Hide stickers", description = "Hidden messages lose their stickers", default = true)]
   stickers:    bool,
   #[setting(key = "hideComponents", title = "Hide buttons and menus", description = "Hidden messages lose their buttons, menus and app layouts", default = true)]
   components:  bool,
   #[setting(key = "placeholder", title = "Show a placeholder", description = "Put a line under a hidden message so you know something is there", default = true)]
   placeholder: bool,
   #[setting(key = "placeholderText", title = "Placeholder text", description = "What the placeholder line says", default = "Media hidden")]
   text:        String,
   #[setting(key = "remembered", title = "Messages remembered", description = "How many hidden messages are kept across restarts, from 100 to 20000. The oldest go first", default = 5000.0)]
   remembered:  f64,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   MessageCreate,
   MessageUpdate,
   History,
   Pins,
   Search,
   Edited,
   Hide,
   Show,
   Line,
}

/// Where the hidden IDs are saved.
const KEY: &str = "hiddenIds";
/// How many untouched copies of hidden messages are kept for Show media.
const ORIGINALS: usize = 400;

#[derive(Default)]
struct State {
   hidden:    VecDeque<u64>,
   lookup:    HashSet<u64>,
   originals: HashMap<u64, String>,
   order:     VecDeque<u64>,
   kinds:     Vec<&'static str>,
   shown:     Option<String>,
   line:      Option<Decorator>,
   hooks:     Vec<Subscription>,
   responses: Vec<Interceptor>,
   _actions:  Vec<Action>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::default();
}

fn kinds(options: &Options) -> Vec<&'static str> {
   let wanted = [options.files, options.embeds, options.stickers, options.components];
   logic::FIELDS.iter().zip(wanted).filter(|(_, on)| *on).map(|((field, _), _)| *field).collect()
}

fn is_hidden(id: u64) -> bool {
   STATE.with_borrow(|state| state.lookup.contains(&id))
}

fn keep_original(id: u64, text: String) {
   STATE.with_borrow_mut(|state| {
      if state.originals.insert(id, text).is_none() {
         state.order.push_back(id);
      }
      while state.order.len() > ORIGINALS {
         if let Some(old) = state.order.pop_front() {
            state.originals.remove(&old);
         }
      }
   });
}

/// Empties the media fields of a message object, and of each forwarded message inside it.
fn strip(json: &Value, kinds: &[&str]) -> bool {
   let mut changed = false;
   for field in kinds {
      if json.get(field).is_some_and(|value| !value.items().is_empty()) {
         changed |= json.set(field, "[]");
      }
   }
   if let Some(snapshots) = json.get("message_snapshots") {
      let mut rebuilt = Vec::new();
      let mut inner = false;
      for snapshot in snapshots.items() {
         let Some(copy) = Value::parse(&snapshot.to_text()) else {
            continue;
         };
         if let Some(message) = copy.get("message").and_then(|message| Value::parse(&message.to_text()))
            && strip(&message, kinds)
         {
            inner |= copy.set("message", &message.to_text());
         }
         rebuilt.push(copy.to_text());
      }
      if inner {
         changed |= json.set("message_snapshots", &format!("[{}]", rebuilt.join(",")));
      }
   }
   changed
}

/// Hides a hidden message's media while Discord's handler or a response still carries it.
fn apply(message: &Message) {
   let Some(id) = message.id() else {
      return;
   };
   if !is_hidden(id) {
      return;
   }
   let json = message.json();
   let kinds = STATE.with_borrow(|state| state.kinds.clone());
   keep_original(id, json.to_text());
   strip(&json, &kinds);
}

fn save() {
   let text = STATE.with_borrow(|state| logic::save(&state.hidden));
   if storage::set(KEY, &text).is_err() {
      toast("Hide Media: could not save the hidden list");
   }
}

fn invalidate(id: Option<u64>) {
   STATE.with_borrow(|state| {
      if let Some(line) = &state.line {
         line.invalidate(id);
      }
   });
}

/// Feeds Discord `json` as an edit of the message, with the server filled in.
fn update(json: &Value, guild: Option<u64>) -> bool {
   if let Some(guild) = guild
      && json.get("guild_id").is_none()
   {
      json.set("guild_id", &format!("\"{guild}\""));
   }
   enqueue(Event::MessageUpdate.name(), &json.to_text()).is_ok()
}

fn media(message: &Message) -> bool {
   let components = message.json().get("components").map_or(0, |list| list.items().len());
   let own = logic::has_media(message.attachments().len(), message.embeds().len(), message.sticker_items().len(), components);
   own || message.snapshots().iter().any(|inner| logic::has_media(inner.attachments().len(), inner.embeds().len(), inner.sticker_items().len(), 0))
}

fn set_hidden(id: u64, hide: bool, options: &Options) {
   STATE.with_borrow_mut(|state| {
      if state.lookup.contains(&id) != hide {
         logic::toggle(&mut state.hidden, id, logic::most(options.remembered));
      }
      state.lookup = state.hidden.iter().copied().collect();
   });
   save();
}

async fn hide(message: &Message) {
   let (Some(id), Some(channel)) = (message.id(), message.channel()) else {
      return;
   };
   let options = Options::load();
   let text = message.json().to_text();
   let Some(copy) = Value::parse(&text) else {
      toast("Hide Media: could not read this message");
      return;
   };
   keep_original(id, text);
   set_hidden(id, true, &options);
   strip(&copy, &kinds(&options));
   if copy.get("channel_id").is_none() {
      copy.set("channel_id", &format!("\"{channel}\""));
   }
   if !update(&copy, message.guild()) {
      toast("Hide Media: hidden from the next time this channel loads");
   }
   invalidate(Some(id));
}

async fn show(message: &Message) {
   let (Some(id), Some(channel)) = (message.id(), message.channel()) else {
      return;
   };
   set_hidden(id, false, &Options::load());
   invalidate(Some(id));
   let kept = STATE.with_borrow_mut(|state| {
      state.order.retain(|old| *old != id);
      state.originals.remove(&id)
   });
   let original = match kept {
      Some(text) => Value::parse(&text),
      None => match get(logic::around(channel, id)).await {
         Ok(response) if (200..300).contains(&response.status) => Value::parse(&response.body).and_then(|list| {
            list.items().into_iter().find(|item| item.get("id").and_then(|found| found.text()).is_some_and(|found| found == id.to_string()))
         }),
         _ => None,
      },
   };
   let shown = original.is_some_and(|json| update(&json, message.guild()));
   if !shown {
      toast("Hide Media: the media comes back the next time this channel loads");
   }
}

fn row(label: &str) -> MessageAction {
   MessageAction { row: Choice { label: label.to_owned(), icon: None, danger: false }, priority: 0, conditional: true, children: Vec::new() }
}

struct HideMedia;

#[sunbird_sdk::plugin(
   settings: Options,
   grants: [rewrite, discord_read, discord_write],
   enabled: false,
   description: "Hides the pictures, files and embeds of the messages you pick, on this device only",
   version: "0.1.0",
   author: "HaloCord (from Equicord's HideMedia)",
   tags: Hook,
)]
impl Plugin for HideMedia {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      let hidden = storage::get(KEY).map(|saved| logic::load(&saved)).unwrap_or_default();
      let all = Filter { channel: None, guild: None, author: None };
      let gateway = |err: sunbird::plugin::gateway::GatewayError| err.name().to_owned();
      let hooks = vec![
         intercept(Hook::MessageCreate.into(), Event::MessageCreate.name(), all).map_err(gateway)?,
         intercept(Hook::MessageUpdate.into(), Event::MessageUpdate.name(), all).map_err(gateway)?,
      ];
      let route = |method: Option<Method>, endpoint: Api| Route { method, endpoint: endpoint.into() };
      let responses = vec![
         intercept_responses(Hook::History.into(), &route(Some(Method::Get), Api::Messages)),
         intercept_responses(Hook::Pins.into(), &route(Some(Method::Get), Api::Pins)),
         intercept_responses(Hook::Search.into(), &route(None, Api::Search)),
         intercept_responses(Hook::Edited.into(), &route(Some(Method::Patch), Api::Message)),
      ];
      let actions = vec![
         add_message_action(Hook::Hide.into(), &row("Hide media")).map_err(|err| err.name().to_owned())?,
         add_message_action(Hook::Show.into(), &row("Show media")).map_err(|err| err.name().to_owned())?,
      ];
      let line = decorate(Hook::Line.into(), Decoration::MessageContent.name(), 0).map_err(|err| err.name().to_owned())?;
      STATE.with_borrow_mut(|state| {
         state.lookup = hidden.iter().copied().collect();
         state.hidden = hidden;
         state.kinds = kinds(&options);
         state.shown = logic::placeholder(&options.text, options.placeholder);
         state.hooks = hooks;
         state.responses = responses;
         state._actions = actions;
         state.line = Some(line);
      });
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      STATE.with_borrow_mut(|state| {
         state.kinds = kinds(&options);
         state.shown = logic::placeholder(&options.text, options.placeholder);
         let most = logic::most(options.remembered);
         let trimmed = state.hidden.len() > most;
         while state.hidden.len() > most {
            state.hidden.pop_front();
         }
         if trimmed {
            state.lookup = state.hidden.iter().copied().collect();
         }
      });
      save();
      invalidate(None);
   }

   fn rewrite(_tag: Hook, payload: &Payload) -> Verdict {
      if let Some(message) = payload.message() {
         apply(&message);
      }
      Verdict::Keep
   }

   async fn discord_rewrite_response(_tag: Hook, _request: Request, status: u16, body: &Body) -> Option<Response> {
      if (200..300).contains(&status) {
         for message in body.messages() {
            apply(&message);
         }
      }
      None
   }

   fn action_visible(tag: Hook, message: &Message) -> bool {
      let Some(id) = message.id() else {
         return false;
      };
      match tag {
         Hook::Hide => !is_hidden(id) && media(message),
         Hook::Show => is_hidden(id),
         _ => false,
      }
   }

   async fn message_action(tag: Hook, _child: Option<u32>, message: &Message) {
      match tag {
         Hook::Hide => hide(message).await,
         Hook::Show => show(message).await,
         _ => {},
      }
   }

   fn render(_tag: Hook, id: u64) -> Option<Rendered> {
      let text = STATE.with_borrow(|state| if state.lookup.contains(&id) { state.shown.clone() } else { None })?;
      Some(Rendered { pieces: vec![Piece { text, color: None, icons: Vec::new() }], tint: None })
   }
}
