mod logic;
mod tracker;

use std::cell::RefCell;

use exports::sunbird::plugin::{
   gateway_send_handler::Verdict,
   ui_handler::Event as UiEvent,
};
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
      sleep,
   },
   log::{
      Level,
      write,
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
      mount,
      toast,
   },
   voice,
};
use sunbird_sdk::{
   Event,
   SendOp,
   Slot,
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
   #[setting(
      key = "rejoinDelay",
      title = "Wait before going back (seconds)",
      description = "How long to wait before rejoining after a forced move or disconnect, so a channel you pick yourself during the wait wins",
      default = 0.2
   )]
   delay:      f64,
}

const SEND: u32 = 1;
/// The account panel button that turns the protection on and off, as in the original.
const TOGGLE: u32 = 2;
/// The original's phone icon.
const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M2 7.4A5.4 5.4 0 0 1 7.4 2c.36 0 .7.22.83.55l1.93 4.64a1 1 0 0 1-.43 1.25L7 10a8.52 8.52 0 0 0 7 7l1.12-2.24a1 1 0 0 1 1.19-.51l5.06 1.56c.38.11.63.46.63.85C22 19.6 19.6 22 16.66 22h-.37C8.39 22 2 15.6 2 7.71V7.4ZM13 3a1 1 0 0 1 1-1 8 8 0 0 1 8 8 1 1 0 1 1-2 0 6 6 0 0 0-6-6 1 1 0 0 1-1-1Z"/><path fill="currentColor" d="M13 7a1 1 0 0 1 1-1 4 4 0 0 1 4 4 1 1 0 1 1-2 0 2 2 0 0 0-2-2 1 1 0 0 1-1-1Z"/></svg>"#;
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
   /// Whether the button has the protection on. It starts off, as in the original.
   armed:   bool,
   button:  Option<(Node, Mounted)>,
}

fn button(armed: bool) -> Component {
   Component::Button(Button {
      label:    if armed { "Disable AntiMove&Deco" } else { "Enable AntiMove&Deco" }.to_owned(),
      icon:     Some(Icon::Svg(ICON.to_owned())),
      style:    ButtonStyle::Icon,
      active:   armed,
      disabled: false,
   })
}

fn place_button() {
   let placed = Node::create(TOGGLE, &button(false)).and_then(|node| {
      let mounted = mount(Slot::AccountActions.name(), &node)?;
      Ok((node, mounted))
   });
   match placed {
      Ok(placed) => STATE.with_borrow_mut(|state| state.button = Some(placed)),
      Err(err) => write(Level::Info, &format!("hc-anti-move: no button: {}", err.name())),
   }
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

struct AntiMove;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, gateway_send, voice],
   description: "Adds a button to prevent being moved or disconnected from a voice channel.",
   version: "0.2.1",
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
      place_button();
      Ok(())
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      if tag != TOGGLE || !matches!(event, UiEvent::Press) {
         return;
      }
      if !STATE.with_borrow(|state| state.armed) {
         // Like the original, it only turns on while you are in a voice channel.
         let in_voice = matches!(voice::state().await, Ok(now) if now.channel.is_some());
         if !in_voice {
            return;
         }
      }
      let armed = STATE.with_borrow_mut(|state| {
         state.armed = !state.armed;
         if let Some((node, _)) = &state.button {
            let _ = node.update(&button(state.armed));
         }
         state.armed
      });
      toast(if armed { "Anti Move Deco Enabled" } else { "Anti Move Deco Disabled" });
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
      let decided = STATE.with_borrow_mut(|state| {
         let moved = state.tracker.read(index as usize, &json);
         if !state.armed {
            return None;
         }
         let mine = moved.iter().rev().find(|moved| moved.user == me)?;
         // A whole server going away (READY, GUILD_DELETE) is no move by anyone.
         if EVENTS.get(index as usize) != Some(&VOICE) {
            return None;
         }
         let old = mine.old.map(|seat| (mine.guild, seat.channel));
         let new = mine.new.map(|seat| (mine.guild, seat.channel));
         let (guild, channel) = logic::back_to(old, new, state.own_at, at, rules)?;
         if !logic::room_for_trip(&state.trips, at) {
            return None;
         }
         state.trips.retain(|trip| at.saturating_sub(*trip) < logic::BURST_MS);
         state.trips.push(at);
         Some((guild, channel, state.own_at))
      });
      let Some((guild, channel, own_at)) = decided else {
         return;
      };
      let wait = logic::delay_ms(options.delay);
      if wait > 0 {
         sleep(wait).await;
         // A move you made yourself during the wait, or arriving back there
         // yourself, wins over the trip back.
         let cancelled = STATE.with_borrow(|state| {
            state.own_at != own_at
               || state
                  .tracker
                  .seats
                  .seat(guild, me)
                  .is_some_and(|seat| seat.channel == channel)
         });
         if cancelled {
            return;
         }
      }
      if let Err(err) = voice::join((guild != 0).then_some(guild), channel).await {
         write(Level::Info, &format!("hc-anti-move: {}", err.name()));
         toast("Anti Move: could not take you back");
      }
   }
}
