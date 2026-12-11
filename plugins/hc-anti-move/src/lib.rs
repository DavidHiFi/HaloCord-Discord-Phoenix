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
   },
   log::{
      Level,
      write,
   },
   settings,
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
      key = "showButton",
      title = "Button by your name",
      description = "A switch beside your mute and deafen buttons that turns undoing moves on or off",
      default = true
   )]
   button:     bool,
}

const SEND: u32 = 1;
/// The account row button.
const TOGGLE: u32 = 2;
const VOICE: &str = Event::VoiceStateUpdate.name();
const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 14 4 9l5-5"/><path d="M4 9h10a6 6 0 0 1 0 12h-3"/></svg>"#;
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
   button:  Option<(Node, Mounted)>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn protected() -> bool {
   let options = Options::load();
   options.moves || options.disconnect
}

fn look(on: bool) -> Component {
   Component::Button(Button {
      label:    format!("Anti Move: {}", if on { "on" } else { "off" }),
      icon:     Some(Icon::Svg(ICON.to_owned())),
      style:    ButtonStyle::Icon,
      active:   on,
      disabled: false,
   })
}

fn refresh() {
   let look = look(protected());
   STATE.with_borrow(|state| {
      if let Some((node, _)) = &state.button {
         let _ = node.update(&look);
      }
   });
}

fn sync_button(show: bool) {
   let placed = show
      .then(|| {
         Node::create(TOGGLE, &look(protected()))
            .and_then(|node| {
               mount(Slot::AccountActions.name(), &node).map(|mounted| (node, mounted))
            })
            .inspect_err(|err| {
               write(Level::Info, &format!("hc-anti-move: no button: {}", err.name()));
            })
            .ok()
      })
      .flatten();
   STATE.with_borrow_mut(|state| state.button = placed);
}

struct AntiMove;

#[sunbird_sdk::plugin(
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
      sync_button(Options::load().button);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::Button) {
         sync_button(options.button);
      } else {
         refresh();
      }
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      if tag != TOGGLE || !matches!(event, UiEvent::Press) {
         return;
      }
      let on = !protected();
      settings::set("preventMove", &settings::Value::Switch(on));
      settings::set("preventDisconnect", &settings::Value::Switch(on));
      refresh();
      toast(if on { "Anti Move on" } else { "Anti Move off" });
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
