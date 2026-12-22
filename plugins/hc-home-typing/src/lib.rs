mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use logic::{
   Shown,
   Typers,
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
      defer,
      now,
      sleep,
   },
   json::Value,
   types::Place,
   ui::{
      Button,
      ButtonStyle,
      Component,
      Icon,
      Mounted,
      Node,
      mount,
      navigate,
   },
};
use sunbird_sdk::{
   Event,
   Slot,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "seconds", title = "Seconds to show", description = "How long the button stays after the last sign of typing (3 to 30)", default = 10.0)]
   seconds: f64,
   #[setting(key = "count", title = "Show how many", description = "Put the number of chats on the button when more than one person types to you", default = true)]
   count:   bool,
}

const TYPING: u32 = 1;
const MESSAGE: u32 = 2;
const READY: u32 = 3;
const TICK: u32 = 4;
const BUTTON: u32 = 10;

const DOTS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="5" cy="12" r="2.5" fill="currentColor"/><circle cx="12" cy="12" r="2.5" fill="currentColor"/><circle cx="19" cy="12" r="2.5" fill="currentColor"/></svg>"#;

#[derive(Default)]
struct State {
   hooks:  Vec<Subscription>,
   typers: Typers,
   shown:  Option<Shown>,
   button: Option<(Node, Mounted)>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   static TICKING: Cell<bool> = const { Cell::new(false) };
}

fn id(json: &Value, key: &str) -> Option<u64> {
   let value = json.get(key)?;
   value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
}

impl State {
   /// Puts the button up, changes it, or takes it down to match who is typing.
   fn draw(&mut self, count: bool) {
      let shown = self.typers.shown(count);
      if shown == self.shown {
         return;
      }
      self.button = None;
      self.shown = shown;
      let Some(shown) = &self.shown else {
         return;
      };
      let button = Component::Button(Button {
         label:    shown.label.clone(),
         icon:     Some(Icon::Svg(DOTS_SVG.to_owned())),
         style:    ButtonStyle::Secondary,
         active:   false,
         disabled: false,
      });
      self.button = Node::create(BUTTON, &button).and_then(|node| Ok((mount(Slot::ServerList.name(), &node)?, node))).ok().map(|(mounted, node)| (node, mounted));
   }
}

fn start_ticking() {
   if !TICKING.replace(true) {
      defer(TICK, 0);
   }
}

struct HomeTyping;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Shows a typing button under Home while someone types to you in your messages",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for HomeTyping {
   async fn init() -> Result<(), String> {
      let all = || Filter { channel: None, guild: None, author: None };
      let gateway = |err: sunbird::plugin::gateway::GatewayError| err.name().to_owned();
      let hooks = vec![
         subscribe(TYPING, Event::TypingStart.name(), all()).map_err(gateway)?,
         subscribe(MESSAGE, Event::MessageCreate.name(), all()).map_err(gateway)?,
         subscribe(READY, Event::Ready.name(), all()).map_err(gateway)?,
      ];
      STATE.with_borrow_mut(|state| state.hooks = hooks);
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      STATE.with_borrow_mut(|state| state.draw(options.count));
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let json = payload.json();
      let options = Options::load();
      STATE.with_borrow_mut(|state| {
         match tag {
            // Only messages to you: a server channel's typing carries its server.
            TYPING if id(&json, "guild_id").is_none() => {
               let (Some(chat), Some(user)) = (id(&json, "channel_id"), id(&json, "user_id")) else {
                  return;
               };
               if Some(user) == current_user() {
                  return;
               }
               state.typers.start(chat, user, now(), logic::keep_ms(options.seconds));
               start_ticking();
            },
            MESSAGE => {
               if let (Some(chat), Some(author)) = (id(&json, "channel_id"), payload.author()) {
                  state.typers.stop(chat, author);
               }
            },
            READY => state.typers.clear(),
            _ => return,
         }
         state.draw(options.count);
      });
   }

   async fn deferred(_tag: u32, _id: u64) {
      loop {
         sleep(1000).await;
         let count = Options::load().count;
         let busy = STATE.with_borrow_mut(|state| {
            state.typers.expire(now());
            state.draw(count);
            state.shown.is_some()
         });
         if !busy {
            TICKING.set(false);
            return;
         }
      }
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      if tag != BUTTON || !matches!(event, UiEvent::Press) {
         return;
      }
      if let Some(chat) = STATE.with_borrow(|state| state.shown.as_ref().map(|shown| shown.chat)) {
         let _ = navigate(None, chat, None);
      }
   }
}
