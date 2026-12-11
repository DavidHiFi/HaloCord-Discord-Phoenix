mod logic;
mod tracker;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use logic::{
   Room,
   Rules,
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
      now,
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
use sunbird_sdk::Slot;
use tracker::{
   EVENTS,
   Tracker,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "button", title = "Dice button by your name", description = "Show the Random voice button next to mute and deafen", default = true)]
   button:  bool,
   #[setting(key = "servers", title = "Only these servers", description = "Server IDs to pick from, split by commas. Empty picks from every server", default = "")]
   servers: String,
   #[setting(key = "minPeople", title = "Fewest people", description = "Skip channels with fewer people than this", default = 1.0)]
   min:     f64,
   #[setting(key = "maxPeople", title = "Most people", description = "Skip channels with more people than this. 0 means no limit", default = 0.0)]
   max:     f64,
}

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Zm2.5 3a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Zm9 0a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3ZM12 10.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3ZM7.5 15a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Zm9 0a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Z"/></svg>"#;

const PRESS: u32 = 1;
/// Gateway hooks are `READ + index` into `EVENTS`.
const READ: u32 = 100;

#[derive(Default)]
struct State {
   tracker: Tracker,
   hooks:   Vec<Subscription>,
   button:  Option<Mounted>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn count(value: f64) -> usize {
   if value.is_finite() && value > 0.0 { value.min(10_000.0) as usize } else { 0 }
}

fn sync_button(show: bool) {
   let placed = show
      .then(|| {
         Node::create(PRESS, &Component::Button(Button {
            label:    "Random voice channel".to_owned(),
            icon:     Some(Icon::Svg(ICON.to_owned())),
            style:    ButtonStyle::Icon,
            active:   false,
            disabled: false,
         }))
         .and_then(|node| mount(Slot::AccountActions.name(), &node))
         .inspect_err(|err| write(Level::Info, &format!("hc-random-voice: no button: {}", err.name())))
         .ok()
      })
      .flatten();
   STATE.with_borrow_mut(|state| state.button = placed);
}

async fn jump() {
   let options = Options::load();
   let (rooms, current) = STATE.with_borrow(|state| {
      let tracker = &state.tracker;
      let rooms: Vec<Room> = tracker
         .rooms
         .iter()
         .map(|(channel, room)| Room { guild: room.guild, channel: *channel, people: tracker.seats.users(*channel).len() })
         .collect();
      let current = current_user().and_then(|me| tracker.seats.find(me)).map(|(_, seat)| seat.channel);
      (rooms, current)
   });
   let rules = Rules {
      servers: logic::server_list(&options.servers),
      min: count(options.min),
      max: count(options.max),
      current,
   };
   let Some(room) = logic::pick(&rooms, &rules, now()) else {
      toast("Random Voice: no voice channel fits your settings right now");
      return;
   };
   if let Err(err) = voice::join(Some(room.guild), room.channel).await {
      write(Level::Info, &format!("hc-random-voice: {}", err.name()));
      toast("Random Voice: could not join that channel");
   }
}

struct RandomVoice;

#[sunbird_sdk::plugin(
   name: "Random Voice",
   platform: "desktop",
   settings: Options,
   grants: [gateway, voice],
   description: "Adds a button that joins a random voice channel with people in it",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for RandomVoice {
   async fn init() -> Result<(), String> {
      let mut hooks = Vec::with_capacity(EVENTS.len());
      for (index, event) in (0u32..).zip(EVENTS) {
         let hook = subscribe(READ + index, event, Filter { channel: None, guild: None, author: None }).map_err(|err| err.name().to_owned())?;
         hooks.push(hook);
      }
      STATE.with_borrow_mut(|state| state.hooks = hooks);
      sync_button(Options::load().button);
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      sync_button(options.button);
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag == PRESS && matches!(event, Event::Press) {
         jump().await;
      }
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let Some(index) = tag.checked_sub(READ) else {
         return;
      };
      let json = payload.json();
      STATE.with_borrow_mut(|state| {
         state.tracker.read(index as usize, &json);
      });
   }
}
