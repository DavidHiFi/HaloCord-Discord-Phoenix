mod logic;

use std::{
   cell::{
      Cell,
      RefCell,
   },
   collections::HashSet,
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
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
      current_user,
      defer,
      now,
      sleep,
   },
   json::{
      Kind,
      Value,
   },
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
      toast,
   },
};
use sunbird_sdk::{
   Event,
   Slot,
};

/// Three typing dots, 24 by 24.
const DOTS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="5" cy="12" r="2.5" fill="currentColor"/><circle cx="12" cy="12" r="2.5" fill="currentColor"/><circle cx="19" cy="12" r="2.5" fill="currentColor"/></svg>"#;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showNames",
      title = "Show the name",
      description = "Name the person typing when only one is; otherwise show how many",
      default = true
   )]
   names:  bool,
   #[setting(
      key = "ignoreGroupDms",
      title = "Ignore group DMs",
      description = "Only show typing in one-to-one DMs",
      default = false
   )]
   groups: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Ready,
   Channel,
   Typing,
   Message,
   Tick,
   Button,
}

#[derive(Default)]
struct State {
   typing: Typing,
   /// Group DM channels, so the group setting can skip them.
   groups: HashSet<u64>,
   button: Option<(Node, Mounted)>,
   drawn:  Option<String>,
   hooks:  Vec<Subscription>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::default();
   static TICKING: Cell<bool> = const { Cell::new(false) };
}

fn id(json: &Value, key: &str) -> Option<u64> {
   json.get(key).and_then(|inner| inner.unsigned())
}

fn text(json: &Value, key: &str) -> Option<String> {
   json.get(key)?.text().filter(|text| !text.is_empty())
}

fn items(json: &Value, key: &str) -> Vec<Value> {
   json.get(key)
      .filter(|list| list.kind() == Kind::Array)
      .map(|list| list.items())
      .unwrap_or_default()
}

fn dots(label: String) -> Component {
   Component::Button(Button {
      label,
      icon: Some(Icon::Svg(DOTS_SVG.to_owned())),
      style: ButtonStyle::Secondary,
      active: false,
      disabled: false,
   })
}

impl State {
   fn person(&mut self, user: &Value) {
      if let (Some(who), Some(name)) =
         (id(user, "id"), text(user, "global_name").or_else(|| text(user, "username")))
      {
         self.typing.name(who, name);
      }
   }

   fn channel(&mut self, channel: &Value) {
      let Some(place) = id(channel, "id") else { return };
      if id(channel, "type") == Some(3) {
         self.groups.insert(place);
      }
      for user in items(channel, "recipients") {
         self.person(&user);
      }
   }

   /// Mounts, updates or removes the button under Home.
   fn draw(&mut self) {
      let label = self.typing.label(Options::load().names);
      if label == self.drawn && self.button.is_some() == label.is_some() {
         return;
      }
      self.drawn.clone_from(&label);
      let Some(label) = label else {
         self.button = None;
         return;
      };
      if let Some((node, _)) = &self.button {
         let _ = node.update(&dots(label));
         return;
      }
      match Node::create(Hook::Button.into(), &dots(label))
         .and_then(|node| Ok((mount(Slot::ServerList.name(), &node)?, node)))
      {
         Ok((mounted, node)) => self.button = Some((node, mounted)),
         Err(err) => {
            self.drawn = None;
            toast(&format!("Home Typing: no room in the server list ({})", err.name()));
         },
      }
   }
}

fn start_ticking() {
   if !TICKING.replace(true) {
      defer(Hook::Tick.into(), 0);
   }
}

struct HomeTyping;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   tags: Hook,
   grants: [gateway],
   description: "Shows typing dots under Home while someone is typing to you in your DMs",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for HomeTyping {
   async fn init() -> Result<(), String> {
      let all = || Filter { channel: None, guild: None, author: None };
      let gateway = |err: GatewayError| err.name().to_owned();
      let hooks = vec![
         subscribe(Hook::Ready.into(), Event::Ready.name(), all()).map_err(gateway)?,
         subscribe(Hook::Channel.into(), Event::ChannelCreate.name(), all()).map_err(gateway)?,
         subscribe(Hook::Typing.into(), Event::TypingStart.name(), all()).map_err(gateway)?,
         subscribe(Hook::Message.into(), Event::MessageCreate.name(), all()).map_err(gateway)?,
      ];
      STATE.with_borrow_mut(|state| state.hooks = hooks);
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      STATE.with_borrow_mut(|state| {
         if Options::load().groups {
            state.typing.clear();
         }
         state.draw();
      });
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      let json = payload.json();
      let started = STATE.with_borrow_mut(|state| match tag {
         Hook::Ready => {
            state.typing.clear();
            state.groups.clear();
            for user in items(&json, "users") {
               state.person(&user);
            }
            for channel in items(&json, "private_channels") {
               state.channel(&channel);
            }
            state.draw();
            false
         },
         Hook::Channel => {
            state.channel(&json);
            false
         },
         Hook::Typing => {
            if payload.guild().is_some() || json.get("guild_id").is_some() {
               return false;
            }
            let (Some(user), Some(channel)) = (payload.author(), payload.channel()) else {
               return false;
            };
            if current_user() == Some(user)
               || (Options::load().groups && state.groups.contains(&channel))
            {
               return false;
            }
            if let Some(member) = json.get("member").and_then(|member| member.get("user")) {
               state.person(&member);
            }
            state.typing.start(user, channel, now());
            state.draw();
            true
         },
         Hook::Message => {
            if payload.guild().is_some() {
               return false;
            }
            if let Some(author) = json.get("author") {
               state.person(&author);
            }
            if let (Some(user), Some(channel)) = (payload.author(), payload.channel())
               && state.typing.stop(user, channel)
            {
               state.draw();
            }
            false
         },
         Hook::Tick | Hook::Button => false,
      });
      if started {
         start_ticking();
      }
   }

   async fn deferred(_tag: Hook, _id: u64) {
      loop {
         sleep(1000).await;
         let busy = STATE.with_borrow_mut(|state| {
            if state.typing.expire(now()) {
               state.draw();
            }
            state.typing.any()
         });
         if !busy {
            TICKING.set(false);
            return;
         }
      }
   }

   async fn ui_event(tag: Hook, event: UiEvent, _place: Place) {
      if !matches!((tag, event), (Hook::Button, UiEvent::Press)) {
         return;
      }
      let Some(channel) = STATE.with_borrow(|state| state.typing.target()) else { return };
      if let Err(err) = navigate(None, channel, None) {
         toast(&format!("Home Typing: could not open that DM ({})", err.name()));
      }
   }
}
