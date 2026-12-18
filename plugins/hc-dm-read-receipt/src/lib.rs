mod logic;

use std::{
   cell::RefCell,
   collections::HashSet,
};

use logic::Receipts;
use sunbird::plugin::{
   discord::{
      Interceptor,
      Method,
      Request,
      Route,
      get,
      observe,
   },
   entities::Body,
   gateway::{
      Filter,
      GatewayError,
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
   ui::{
      Decorator,
      Piece,
      Rendered,
      decorate,
   },
};
use sunbird_sdk::Decoration;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "seenText",
      title = "Seen text",
      description = "Drawn under your last message once the other person wrote after it",
      default = "Seen"
   )]
   seen_text:   String,
   #[setting(
      key = "showTyping",
      title = "Show typing",
      description = "Add the typing text while the other person is typing",
      default = true
   )]
   show_typing: bool,
   #[setting(
      key = "typingText",
      title = "Typing text",
      description = "Added after the seen text while they type",
      default = "typing..."
   )]
   typing_text: String,
   #[setting(
      key = "typingSeconds",
      title = "Typing lasts (seconds)",
      description = "How long one typing signal keeps the text up. Discord sends one every 10 \
                     seconds",
      default = 10.0
   )]
   typing_secs: f64,
   #[setting(
      key = "groups",
      title = "Group DMs too",
      description = "Also mark your last message in group DMs when anyone there writes after it",
      default = false
   )]
   groups:      bool,
   #[setting(
      key = "color",
      title = "Colour",
      description = "Hex colour of the text, like #9399b2",
      default = "#9399b2"
   )]
   color:       String,
}

const GREY: u32 = 0xFF94_9BA4;

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   /// A channel's messages loaded over the API.
   Loaded,
   /// A new message.
   Created,
   /// A message was deleted.
   Deleted,
   /// Someone started typing.
   Typing,
   /// A DM opened.
   Opened,
   /// The line under your last message.
   Row,
   /// Signed in: Discord answers requests from here on.
   Ready,
}

#[derive(Default)]
struct State {
   receipts: Receipts,
   dms:      HashSet<u64>,
   row:      Option<Decorator>,
   hooks:    Vec<Interceptor>,
   subs:     Vec<Subscription>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn redraw(ids: &[u64]) {
   STATE.with_borrow(|state| {
      if let Some(row) = &state.row {
         for id in ids {
            row.invalidate(Some(*id));
         }
      }
   });
}

fn snowflake(json: &Value, key: &str) -> Option<u64> {
   json.get(key).and_then(|id| id.unsigned())
}

fn is_dm(channel: u64) -> bool {
   STATE.with_borrow(|state| state.dms.contains(&channel))
}

/// Learns DM `channel` from a channel object or an event's `channel_type`.
fn learn(channel: u64, kind: Option<i64>) {
   if kind.is_some_and(|kind| logic::is_dm(kind, Options::load().groups)) {
      STATE.with_borrow_mut(|state| state.dms.insert(channel));
   }
}

async fn load_dms() {
   let reply = match get("/users/@me/channels".to_owned()).await {
      Ok(reply) if reply.status == 200 => reply,
      Ok(reply) => return write(Level::Info, &format!("DM list: status {}", reply.status)),
      Err(err) => return write(Level::Info, &format!("DM list: {err:?}")),
   };
   let groups = Options::load().groups;
   let dms: HashSet<u64> = Value::parse(&reply.body)
      .map(|list| list.items())
      .unwrap_or_default()
      .iter()
      .filter(|channel| {
         channel
            .get("type")
            .and_then(|kind| kind.integer())
            .is_some_and(|kind| logic::is_dm(kind, groups))
      })
      .filter_map(|channel| snowflake(channel, "id"))
      .collect();
   STATE.with_borrow_mut(|state| state.dms.extend(dms));
}

fn note(channel: u64, id: u64, author: Option<u64>) {
   let Some(me) = current_user() else {
      return;
   };
   let changed =
      STATE.with_borrow_mut(|state| state.receipts.message(channel, id, author == Some(me)));
   redraw(&changed);
}

fn typing_ms(options: &Options) -> u32 {
   if options.typing_secs.is_finite() {
      #[expect(
         clippy::cast_possible_truncation,
         clippy::cast_sign_loss,
         reason = "clamped"
      )]
      let ms = (options.typing_secs.clamp(1.0, 60.0) * 1000.0) as u32;
      ms
   } else {
      10_000
   }
}

async fn typing(json: &Value) {
   let (Some(channel), Some(user)) = (snowflake(json, "channel_id"), snowflake(json, "user_id"))
   else {
      return;
   };
   if !is_dm(channel) || current_user() == Some(user) {
      return;
   }
   let options = Options::load();
   if !options.show_typing {
      return;
   }
   let span = typing_ms(&options);
   let changed =
      STATE.with_borrow_mut(|state| state.receipts.typing(channel, now() + u64::from(span)));
   redraw(&changed.into_iter().collect::<Vec<_>>());
   sleep(span + 250).await;
   let over = STATE.with_borrow_mut(|state| state.receipts.typing_over(channel, now()));
   redraw(&over.into_iter().collect::<Vec<_>>());
}

struct DmReadReceipt;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   tags: Hook,
   grants: [gateway, discord_read],
   description: "Shows Seen under your last DM once the other person writes back, and typing while they type",
   version: "0.1.2",
   author: "DavidHiFi",
)]
impl Plugin for DmReadReceipt {
   async fn init() -> Result<(), String> {
      let hooks = vec![observe(Hook::Loaded.into(), &Route {
         method:   Some(Method::Get),
         endpoint: sunbird_sdk::Api::Messages.into(),
      })];
      let all = || {
         Filter {
            channel: None,
            guild:   None,
            author:  None,
         }
      };
      let gateway = |err: GatewayError| err.name().to_owned();
      let mut subs = vec![
         subscribe(Hook::Created.into(), "MESSAGE_CREATE", all()).map_err(gateway)?,
         subscribe(Hook::Deleted.into(), "MESSAGE_DELETE", all()).map_err(gateway)?,
      ];
      for (hook, event) in [
         (Hook::Typing, "TYPING_START"),
         (Hook::Opened, "CHANNEL_CREATE"),
         (Hook::Ready, "READY"),
      ] {
         match subscribe(hook.into(), event, all()) {
            Ok(sub) => subs.push(sub),
            Err(err) => write(Level::Info, &format!("no {event} here: {}", err.name())),
         }
      }
      let row = decorate(Hook::Row.into(), Decoration::MessageContent.name(), 0)
         .map_err(|err| err.name().to_owned())?;
      STATE.with_borrow_mut(|state| {
         state.hooks = hooks;
         state.subs = subs;
         state.row = Some(row);
      });
      // Started before sign-in, READY asks instead.
      if current_user().is_some() {
         load_dms().await;
      }
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, _settings: Options) {
      if matches!(key, OptionsKey::Groups) {
         STATE.with_borrow_mut(|state| state.dms.clear());
         load_dms().await;
      }
      STATE.with_borrow(|state| {
         if let Some(row) = &state.row {
            row.invalidate(None);
         }
      });
   }

   async fn discord_response(_tag: Hook, request: Request, status: u16, body: &Body) {
      let Some(channel) = request.channel.filter(|channel| is_dm(*channel)) else {
         return;
      };
      if !(200..300).contains(&status) {
         return;
      }
      for message in body.messages() {
         if let Some(id) = message.id() {
            note(channel, id, message.author().and_then(|author| author.id()));
         }
      }
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      let json = payload.json();
      match tag {
         Hook::Created => {
            let Some(channel) = payload.channel() else {
               return;
            };
            if payload.guild().is_none() {
               learn(
                  channel,
                  json.get("channel_type").and_then(|kind| kind.integer()),
               );
            }
            if let (true, Some(id)) = (is_dm(channel), payload.id()) {
               note(channel, id, payload.author());
            }
         },
         Hook::Deleted => {
            if let (Some(channel), Some(id)) = (payload.channel(), payload.id()) {
               let gone = STATE.with_borrow_mut(|state| state.receipts.deleted(channel, id));
               if gone {
                  redraw(&[id]);
               }
            }
         },
         Hook::Typing => typing(&json).await,
         Hook::Opened => {
            if let Some(channel) = snowflake(&json, "id") {
               learn(channel, json.get("type").and_then(|kind| kind.integer()));
            }
         },
         Hook::Ready => load_dms().await,
         Hook::Loaded | Hook::Row => {},
      }
   }

   fn render(_tag: Hook, id: u64) -> Option<Rendered> {
      let options = Options::load();
      let mark = STATE.with_borrow(|state| state.receipts.mark(id, now(), options.show_typing))?;
      let text = logic::label(mark, &options.seen_text, &options.typing_text);
      if text.is_empty() {
         return None;
      }
      let color = logic::color(&options.color).unwrap_or(GREY);
      Some(Rendered {
         pieces: vec![Piece {
            text,
            color: Some(color),
            icons: Vec::new(),
         }],
         tint:   None,
      })
   }
}
