mod logic;
mod tracker;

use std::cell::RefCell;

use exports::sunbird::plugin::gateway_send_handler::Verdict;
use logic::Rules;
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   gateway_send::{
      SendHook,
      intercept,
   },
   host::{
      current_user,
      now,
   },
   log::{
      Level,
      write,
   },
   ui::toast,
   voice,
};
use sunbird_sdk::{
   Event,
   SendOp,
};
use tracker::{
   EVENTS,
   Tracker,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "preventMove", title = "Undo moves", description = "Go back when someone moves you to another voice channel", default = true)]
   moves:      bool,
   #[setting(key = "preventDisconnect", title = "Undo disconnects", description = "Go back when someone disconnects you from voice", default = true)]
   disconnect: bool,
}

const SEND: u32 = 1;
const VOICE: &str = Event::VoiceStateUpdate.name();
/// Gateway hooks are `READ + index` into `EVENTS`.
const READ: u32 = 100;

#[derive(Default)]
struct State {
   tracker: Tracker,
   hooks:   Vec<Subscription>,
   send:    Option<SendHook>,
   /// When you last changed voice yourself.
   own_at:  Option<u64>,
   /// When this plugin last took you back.
   trips:   Vec<u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

struct AntiMove;

#[sunbird_sdk::plugin(
   name: "Anti Move",
   platform: "desktop",
   settings: Options,
   grants: [gateway, gateway_send, voice],
   description: "Takes you back when someone else moves you or disconnects you from voice",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for AntiMove {
   async fn init() -> Result<(), String> {
      let mut hooks = Vec::with_capacity(EVENTS.len());
      for (index, event) in (0u32..).zip(EVENTS) {
         let hook = subscribe(READ + index, event, Filter { channel: None, guild: None, author: None }).map_err(|err| err.name().to_owned())?;
         hooks.push(hook);
      }
      let send = intercept(SEND, SendOp::VoiceStateUpdate.op()).map_err(|err| format!("{err:?}"))?;
      STATE.with_borrow_mut(|state| {
         state.hooks = hooks;
         state.send = Some(send);
      });
      Ok(())
   }

   fn gateway_send(_tag: u32, op: u32, _d: String) -> Verdict {
      if op == SendOp::VoiceStateUpdate.op() {
         STATE.with_borrow_mut(|state| state.own_at = Some(now()));
      }
      Verdict::Keep
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let Some(index) = tag.checked_sub(READ) else {
         return;
      };
      let json = payload.json();
      let Some(me) = current_user() else {
         return;
      };
      let options = Options::load();
      let rules = Rules { moves: options.moves, disconnect: options.disconnect };
      let at = now();
      let target = STATE.with_borrow_mut(|state| {
         let moved = state.tracker.read(index as usize, &json);
         let mine = moved.iter().rev().find(|moved| moved.user == me)?;
         // A whole server going away (READY, GUILD_DELETE) is no move by anyone.
         if EVENTS.get(index as usize) != Some(&VOICE) {
            return None;
         }
         let old = mine.old.map(|seat| (mine.guild, seat.channel));
         let new = mine.new.map(|seat| (mine.guild, seat.channel));
         let target = logic::back_to(old, new, state.own_at, at, rules)?;
         if !logic::room_for_trip(&state.trips, at) {
            return None;
         }
         state.trips.retain(|trip| at.saturating_sub(*trip) < logic::BURST_MS);
         state.trips.push(at);
         Some(target)
      });
      let Some((guild, channel)) = target else {
         return;
      };
      if let Err(err) = voice::join((guild != 0).then_some(guild), channel).await {
         write(Level::Info, &format!("hc-anti-move: {}", err.name()));
         toast("Anti Move: could not take you back");
      }
   }
}
