mod logic;

use std::cell::RefCell;

use logic::Flags;
use sunbird::plugin::{
   gateway::{
      Filter,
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
   ui::toast,
   voice,
};
use sunbird_sdk::Event;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "cooldown", title = "Seconds between fixes", description = "Send your state again at most once in this many seconds (5 to 600)", default = 15.0)]
   cooldown: f64,
   #[setting(key = "settle", title = "Seconds to wait first", description = "How long Discord may stay out of step before it is fixed, so your own quick clicks settle (1 to 30)", default = 2.0)]
   settle:   f64,
   #[setting(key = "notify", title = "Show a note", description = "Show a short note each time your state is sent again", default = false)]
   notify:   bool,
}

const VOICE: u32 = 1;

#[derive(Default)]
struct State {
   hook:     Option<Subscription>,
   /// What Discord last said about your own seat.
   server:   Option<Flags>,
   /// Bumped by every event about you, so only the newest wait acts.
   round:    u64,
   /// When the last fix went out.
   last_fix: Option<u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn id(json: &Value, key: &str) -> Option<u64> {
   let value = json.get(key)?;
   value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
}

fn flag(json: &Value, key: &str) -> bool {
   json.get(key).and_then(|value| value.boolean()).unwrap_or(false)
}

/// Your own seat as your client knows it now, or none out of a call.
async fn client() -> Option<Flags> {
   let state = voice::state().await.ok()?;
   let channel = state.channel.filter(|_| state.connected)?;
   Some(Flags { channel, self_mute: state.self_mute, self_deaf: state.self_deaf })
}

struct VoiceStateFix;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, voice],
   description: "Sends your real voice state again when Discord shows you muted or deafened wrongly",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for VoiceStateFix {
   async fn init() -> Result<(), String> {
      let hook = subscribe(VOICE, Event::VoiceStateUpdate.name(), Filter { channel: None, guild: None, author: None }).map_err(|err| err.name().to_owned())?;
      STATE.with_borrow_mut(|state| state.hook = Some(hook));
      Ok(())
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      if tag != VOICE {
         return;
      }
      let json = payload.json();
      let Some(me) = current_user() else {
         return;
      };
      if id(&json, "user_id") != Some(me) {
         return;
      }
      let server = id(&json, "channel_id").map(|channel| Flags { channel, self_mute: flag(&json, "self_mute"), self_deaf: flag(&json, "self_deaf") });
      let round = STATE.with_borrow_mut(|state| {
         state.server = server;
         state.round += 1;
         state.round
      });
      if !logic::out_of_step(server, client().await) {
         return;
      }
      let options = Options::load();
      sleep(logic::settle_ms(options.settle)).await;
      let (server, newest, last) = STATE.with_borrow(|state| (state.server, state.round == round, state.last_fix));
      if !newest || !logic::out_of_step(server, client().await) {
         return;
      }
      let at = now();
      if !logic::may_fix(last, at, logic::cooldown_ms(options.cooldown)) {
         return;
      }
      STATE.with_borrow_mut(|state| state.last_fix = Some(at));
      match voice::resend_state().await {
         Ok(()) => {
            if options.notify {
               toast("Voice State Fix: sent your real voice state again");
            }
         },
         // Deafened, the fork refuses: flipping back would open the microphone.
         Err(err) => write(Level::Info, &format!("hc-voice-state-fix: {}", err.name())),
      }
   }
}
