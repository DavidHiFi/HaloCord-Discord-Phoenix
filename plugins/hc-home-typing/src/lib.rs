mod logic;

use std::cell::RefCell;

use logic::Typing;
use sunbird::plugin::{
   gateway::{
      Filter,
      GatewayError,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      defer,
      now,
      sleep,
   },
   json::Value,
   ui::{
      Decorator,
      Piece,
      Rendered,
      decorate,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "mark",
      title = "Mark",
      description = "Shown under the home button while someone is typing",
      default = "…"
   )]
   mark:        String,
   #[setting(
      key = "clearAfter",
      title = "Seconds shown",
      description = "How long a typing mark stays after the last typing event",
      default = 10.0
   )]
   clear_after: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Typing,
   Clear,
   Row,
}

#[derive(Default)]
struct State {
   typing: Typing,
   row:    Option<Decorator>,
   subs:   Vec<Subscription>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

/// How long a mark stays, in milliseconds, from the setting.
fn keep_ms(options: &Options) -> u64 {
   if options.clear_after.is_finite() && options.clear_after >= 1.0 {
      (options.clear_after.min(120.0) * 1000.0) as u64
   } else {
      10_000
   }
}

/// Asks the home row to draw again.
fn refresh() {
   STATE.with_borrow(|state| {
      if let Some(row) = &state.row {
         row.invalidate(None);
      }
   });
}

/// The channel a typing event is in.
fn channel_of(json: &Value) -> u64 {
   json.get("channel_id")
      .and_then(|id| id.text())
      .and_then(|id| id.parse().ok())
      .unwrap_or(0)
}

struct HomeTyping;

#[sunbird_sdk::plugin(
   settings: Options,
   tags: Hook,
   grants: [gateway],
   description: "Shows a typing mark under the home button while someone is typing",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for HomeTyping {
   async fn init() -> Result<(), String> {
      let row = decorate(Hook::Row.into(), "home-button", 0)
         .map_err(|err| format!("no home button decoration: {}", err.name()))?;
      let all = || Filter {
         channel: None,
         guild:   None,
         author:  None,
      };
      let gateway = |err: GatewayError| err.name().to_owned();
      let sub = subscribe(Hook::Typing.into(), "TYPING_START", all()).map_err(gateway)?;
      STATE.with_borrow_mut(|state| {
         state.row = Some(row);
         state.subs.push(sub);
      });
      Ok(())
   }

   fn setting_changed(_key: OptionsKey, _settings: Options) {
      refresh();
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      if tag != Hook::Typing {
         return;
      }
      let channel = channel_of(&payload.json());
      if channel == 0 {
         return;
      }
      let expires = now().saturating_add(keep_ms(&Options::load()));
      if STATE.with_borrow_mut(|state| state.typing.mark(channel, expires)) {
         refresh();
      }
      defer(Hook::Clear.into(), channel);
   }

   async fn deferred(tag: Hook, channel: u64) {
      if tag != Hook::Clear {
         return;
      }
      sleep(u32::try_from(keep_ms(&Options::load())).unwrap_or(10_000)).await;
      if STATE.with_borrow_mut(|state| state.typing.settle(channel, now())) {
         refresh();
      }
   }

   fn render(_tag: Hook, _id: u64) -> Option<Rendered> {
      let mark = Options::load().mark.trim().to_owned();
      if mark.is_empty() || !STATE.with_borrow_mut(|state| state.typing.active(now())) {
         return None;
      }
      Some(Rendered {
         pieces: vec![Piece {
            text: mark,
            color: None,
            icons: Vec::new(),
         }],
         tint: None,
      })
   }
}
