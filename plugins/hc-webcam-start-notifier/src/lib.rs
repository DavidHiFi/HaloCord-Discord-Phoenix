mod logic;

use std::cell::RefCell;

use logic::Cameras;
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::current_user,
   json::Value,
   ui::notify,
};
use sunbird_sdk::Event;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "playInPrivate",
      title = "In DM calls",
      description = "Tell me in calls in DMs and group DMs",
      default = true
   )]
   private:  bool,
   #[setting(
      key = "playInServer",
      title = "In server voice channels",
      description = "Tell me in voice channels on servers",
      default = true
   )]
   server:   bool,
   #[setting(
      key = "whenOff",
      title = "When a camera turns off",
      description = "Also tell me when someone turns their camera off",
      default = true
   )]
   when_off: bool,
   #[setting(
      key = "ignoreSelf",
      title = "Skip my own camera",
      description = "Say nothing when you turn your own camera on or off",
      default = true
   )]
   skip_me:  bool,
}

#[derive(Default)]
struct State {
   cameras: Cameras,
   private: bool,
   _hook:   Option<Subscription>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::default();
}

fn id(json: &Value, key: &str) -> Option<u64> {
   json.get(key).and_then(|inner| inner.unsigned())
}

/// The name a server shows for the person, or their account name.
fn name(json: &Value) -> String {
   let member = json.get("member");
   let user = member.as_ref().and_then(|member| member.get("user"));
   let pick = |value: Option<&Value>, key: &str| value.and_then(|inner| inner.get(key)?.text());
   pick(member.as_ref(), "nick")
      .or_else(|| pick(user.as_ref(), "global_name"))
      .or_else(|| pick(user.as_ref(), "username"))
      .unwrap_or_default()
}

struct WebcamStartNotifier;

#[sunbird_sdk::plugin(
   name: "Webcam Start Notifier",
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Shows a banner when someone in your voice call turns their camera on or off",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for WebcamStartNotifier {
   async fn init() -> Result<(), String> {
      let all = Filter { channel: None, guild: None, author: None };
      let hook = subscribe(0, Event::VoiceStateUpdate.name(), all)
         .map_err(|err| format!("voice states: {}", err.name()))?;
      STATE.with_borrow_mut(|state| state._hook = Some(hook));
      Ok(())
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      let json = payload.json();
      let Some(user) = id(&json, "user_id") else {
         return;
      };
      let channel = id(&json, "channel_id");
      let video = json.get("self_video").and_then(|inner| inner.boolean());
      let me = current_user();
      let options = Options::load();
      let changed = STATE.with_borrow_mut(|state| {
         if Some(user) == me {
            if state.cameras.call() != channel {
               state.private = id(&json, "guild_id").is_none();
            }
            state.cameras.join(channel);
         }
         let changed = state.cameras.update(user, channel, video)?;
         let wanted = if state.private { options.private } else { options.server };
         (wanted && !(options.skip_me && Some(user) == me)).then_some(changed)
      });
      match changed {
         Some(true) => notify(&logic::text(&name(&json), true), None, false),
         Some(false) if options.when_off => notify(&logic::text(&name(&json), false), None, false),
         _ => {},
      }
   }
}
