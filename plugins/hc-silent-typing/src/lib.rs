//! Silent Typing (TestCord's SilentTypingEnhanced idea): Discord is never
//! told you are typing while the switch is on, except in the chats you list
//! when per-chat mode is on. A button by the message box (or in the header)
//! and `/silenttype` flip it; the button flips one chat in per-chat mode.
mod logic;

use std::collections::HashMap;

use exports::sunbird::plugin::discord_write_handler::RequestVerdict;
use exports::sunbird::plugin::ui_handler;
use logic::Press;
use sunbird::plugin::{
   commands::{
      Command,
      Outcome,
      register,
   },
   discord::{
      Interceptor,
      Method,
      Request,
      Route,
   },
   discord_write::intercept_requests,
   entities::Body,
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   json::{
      Kind,
      Value,
   },
   log::{
      Level,
      write,
   },
   settings::{
      self,
      Value as SettingValue,
   },
   types::Place,
   ui::{
      Button,
      ButtonStyle,
      Component,
      Mounted,
      Node,
      current_place,
      mount,
      toast,
   },
};
use sunbird_sdk::{
   Api,
   Event,
   Slot,
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Location {
   #[choice(value = "chatbar", label = "Chat bar")]
   ChatBar,
   #[choice(value = "headerbar", label = "Header bar")]
   HeaderBar,
   #[choice(value = "channeltoolbar", label = "Channel toolbar")]
   ChannelToolbar,
   #[choice(value = "disabled", label = "Disabled")]
   Disabled,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "location",
      title = "Button place",
      description = "Where to show the button. Chat bar sits by the message box, header spots up top",
      default = Location::ChatBar
   )]
   location: Location,
   #[setting(
      key = "showIcon",
      title = "Show the button",
      description = "Show a button for toggling silent typing",
      default = true
   )]
   show_icon: bool,
   #[setting(
      key = "isEnabled",
      title = "Silent typing",
      description = "Hide that you are typing. The button and /silenttype flip this too",
      default = true
   )]
   enabled: bool,
   #[setting(
      key = "specificChats",
      title = "Per-chat exceptions",
      description = "The button then turns silent typing on or off for the open chat instead of everywhere. Chats on the list below still show you typing",
      default = false
   )]
   specific: bool,
   #[setting(
      key = "disabledFor",
      title = "Typing shows in these chats",
      description = "Server or user ids, split by commas, where typing still shows (per-chat mode)",
      default = ""
   )]
   disabled_for: String,
}

const COMMAND: u32 = 0;
const TYPING: u32 = 1;
const READY: u32 = 2;
const GUILD: u32 = 3;
const CHANNEL: u32 = 4;
const BUTTON: u32 = 5;

const KEYS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 576 512"><path fill="currentColor" d="M528 448H48c-26.51 0-48-21.49-48-48V112c0-26.51 21.49-48 48-48h480c26.51 0 48 21.49 48 48v288c0 26.51-21.49 48-48 48zM128 180v-40c0-6.627-5.373-12-12-12H76c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm-336 96v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm-336 96v-40c0-6.627-5.373-12-12-12H76c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm288 0v-40c0-6.627-5.373-12-12-12H172c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h232c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12z"/></svg>"#;
const KEYS_OFF: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 576 512"><path fill="currentColor" d="M528 448H48c-26.51 0-48-21.49-48-48V112c0-26.51 21.49-48 48-48h480c26.51 0 48 21.49 48 48v288c0 26.51-21.49 48-48 48zM128 180v-40c0-6.627-5.373-12-12-12H76c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm-336 96v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm-336 96v-40c0-6.627-5.373-12-12-12H76c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12zm288 0v-40c0-6.627-5.373-12-12-12H172c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h232c6.627 0 12-5.373 12-12zm96 0v-40c0-6.627-5.373-12-12-12h-40c-6.627 0-12 5.373-12 12v40c0 6.627 5.373 12 12 12h40c6.627 0 12-5.373 12-12z"/><path d="M13 432L590 48" stroke="#ed4245" stroke-width="72" stroke-linecap="round" fill="none"/></svg>"##;

#[derive(Default)]
struct State {
   hooks:    Vec<Subscription>,
   calls:    Vec<Interceptor>,
   command:  Option<Command>,
   button:   Option<(Node, Mounted)>,
}

thread_local! {
   static STATE: std::cell::RefCell<State> = std::cell::RefCell::new(State::default());
   /// Channel id to its guild id, none for DMs. Kept apart from `STATE`
   /// because drawing the button reads it while `STATE` is held.
   static GUILDS: std::cell::RefCell<HashMap<u64, Option<u64>>> = std::cell::RefCell::new(HashMap::new());
}

fn id(json: &Value, key: &str) -> Option<u64> {
   let value = json.get(key)?;
   value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
}

fn items(json: &Value, key: &str) -> Vec<Value> {
   json.get(key).filter(|list| list.kind() == Kind::Array).map(|list| list.items()).unwrap_or_default()
}

fn learn_guild(guild: &Value) {
   let Some(guild_id) = id(guild, "id") else { return };
   GUILDS.with_borrow_mut(|guilds| {
      for channel in items(guild, "channels") {
         if let Some(channel) = id(&channel, "id") {
            guilds.insert(channel, Some(guild_id));
         }
      }
      for thread in items(guild, "threads") {
         if let Some(thread) = id(&thread, "id") {
            guilds.insert(thread, Some(guild_id));
         }
      }
   });
}

fn learn_ready(json: &Value) {
   for guild in items(json, "guilds") {
      learn_guild(&guild);
   }
   GUILDS.with_borrow_mut(|guilds| {
      for channel in items(json, "private_channels") {
         if let Some(channel) = id(&channel, "id") {
            guilds.insert(channel, None);
         }
      }
   });
}

/// The guild-or-channel id the original keyed its list on.
fn chat_id(channel: u64) -> u64 {
   GUILDS.with_borrow(|guilds| guilds.get(&channel).copied().flatten().unwrap_or(channel))
}

fn silent_here(channel: u64) -> bool {
   let options = Options::load();
   logic::silent(options.enabled, options.specific, &logic::list(&options.disabled_for), chat_id(channel))
}

fn look() -> Component {
   let options = Options::load();
   let header = matches!(options.location, Location::HeaderBar | Location::ChannelToolbar);
   let here = current_place();
   // The header button shows and flips the global switch, as it did before;
   // the chat bar button speaks for the open chat.
   let on = if header { options.enabled } else { here.channel.is_some_and(silent_here) };
   let label = if header {
      logic::header_label(on)
   } else {
      logic::chat_label(options.enabled, options.specific, on, here.guild.is_some())
   };
   Component::Button(Button {
      label: label.to_owned(),
      icon: Some(if header {
         // The header bar draws only Discord's own icons.
         sunbird::plugin::types::Icon::Mana("Keyboard".to_owned())
      } else {
         sunbird::plugin::types::Icon::Svg((if on { KEYS_OFF } else { KEYS }).to_owned())
      }),
      style: ButtonStyle::Icon,
      active: on,
      disabled: false,
   })
}

impl State {
   fn refresh(&self) {
      if let Some((node, _)) = &self.button {
         let _ = node.update(&look());
      }
   }

   fn place_button(&mut self, options: &Options) {
      self.button = None;
      if !options.show_icon || options.location == Location::Disabled {
         return;
      }
      let slot = match options.location {
         Location::ChatBar => Slot::ComposerActions.name(),
         Location::HeaderBar | Location::ChannelToolbar => Slot::HeaderActions.name(),
         Location::Disabled => return,
      };
      match Node::create(BUTTON, &look()).and_then(|node| mount(slot, &node).map(|mounted| (node, mounted))) {
         Ok(held) => self.button = Some(held),
         Err(err) => write(Level::Info, &format!("silent-typing: no button: {}", err.name())),
      }
   }
}

/// Flips the global switch, or this chat's place on the list, as the
/// button press would. Answers with the new state in words.
fn flip(channel: Option<u64>) -> String {
   let options = Options::load();
   match channel.and_then(|channel| match logic::press(options.enabled, options.specific, chat_id(channel)) {
      Press::Global => None,
      Press::Chat(id) => Some(id),
   }) {
      Some(id) => {
         let mut ids = logic::list(&options.disabled_for);
         if ids.contains(&id) {
            ids.retain(|known| *known != id);
         } else {
            ids.push(id);
         }
         let _ = settings::set("disabledFor", &SettingValue::Text(logic::render(&ids)));
         STATE.with_borrow(|state| state.refresh());
         if logic::silent(options.enabled, options.specific, &ids, id) {
            "Silent typing is on in this chat.".to_owned()
         } else {
            "Typing will show in this chat.".to_owned()
         }
      },
      None => {
         let on = !options.enabled;
         let _ = settings::set("isEnabled", &SettingValue::Switch(on));
         STATE.with_borrow(|state| state.refresh());
         if on {
            "Silent typing enabled!".to_owned()
         } else {
            "Silent typing disabled!".to_owned()
         }
      },
   }
}

struct SilentTyping;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, discord_write],
   enabled: false,
   description: "Silent Typing: hides that you are typing, everywhere or in chats you pick",
   version: "0.1.3",
   author: "Halo (from TestCord's SilentTypingEnhanced)",
)]
impl Plugin for SilentTyping {
   async fn init() -> Result<(), String> {
      let all = || Filter { channel: None, guild: None, author: None };
      let gateway = |err: sunbird::plugin::gateway::GatewayError| err.name().to_owned();
      let hooks = vec![
         subscribe(READY, Event::Ready.name(), all()).map_err(gateway)?,
         subscribe(GUILD, Event::GuildCreate.name(), all()).map_err(gateway)?,
         subscribe(CHANNEL, Event::ChannelCreate.name(), all()).map_err(gateway)?,
      ];
      let route = Route {
         method: Some(Method::Post),
         endpoint: Api::Typing.into(),
      };
      let calls = vec![intercept_requests(TYPING, &route)];
      let command = register(COMMAND, "silenttype", "Turn hiding that you are typing on or off", None)
         .map_err(|err| format!("/silenttype: {err:?}"))?;
      let options = Options::load();
      STATE.with_borrow_mut(|state| {
         state.hooks = hooks;
         state.calls = calls;
         state.command = Some(command);
         state.place_button(&options);
      });
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      STATE.with_borrow_mut(|state| match key {
         OptionsKey::Location | OptionsKey::ShowIcon => state.place_button(&options),
         OptionsKey::Enabled | OptionsKey::Specific | OptionsKey::DisabledFor => state.refresh(),
      });
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      match tag {
         READY => learn_ready(&payload.json()),
         GUILD => learn_guild(&payload.json()),
         CHANNEL => {
            let json = payload.json();
            if let Some(channel) = id(&json, "id") {
               let guild = id(&json, "guild_id");
               GUILDS.with_borrow_mut(|guilds| {
                  guilds.insert(channel, guild);
               });
            }
         },
         _ => {},
      }
   }

   fn discord_request(_tag: u32, request: Request, _body: &Body) -> RequestVerdict {
      let Some(channel) = request.channel else {
         return RequestVerdict::Keep;
      };
      if silent_here(channel) {
         RequestVerdict::Drop
      } else {
         RequestVerdict::Keep
      }
   }

   async fn command(_tag: u32, args: String, _place: Place) -> Outcome {
      // The command always flips the global switch, like the original; only
      // the button flips one chat in per-chat mode.
      let on = logic::wanted(&args).unwrap_or_else(|| !Options::load().enabled);
      let _ = settings::set("isEnabled", &SettingValue::Switch(on));
      STATE.with_borrow(|state| state.refresh());
      Outcome::Reply(if on {
         "Silent typing enabled!".to_owned()
      } else {
         "Silent typing disabled!".to_owned()
      })
   }

   async fn ui_event(_tag: u32, event: ui_handler::Event, place: Place) {
      if let ui_handler::Event::Press = event {
         let chat = (Options::load().location == Location::ChatBar)
            .then(|| place.channel.or(current_place().channel))
            .flatten();
         let note = flip(chat);
         toast(&note);
      }
   }
}