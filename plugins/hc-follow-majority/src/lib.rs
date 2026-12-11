mod logic;
mod tracker;

use std::{
   cell::RefCell,
   collections::HashSet,
};

use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::current_user,
   log::{
      Level,
      write,
   },
   ui::toast,
   voice,
};
use tracker::{
   EVENTS,
   Tracker,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "percent", title = "Share that must move (percent)", description = "Follow once at least this share of the people you were with are in one other channel", default = 50.0)]
   percent: f64,
   #[setting(key = "minPeople", title = "Fewest people", description = "Follow only when at least this many of them moved together", default = 2.0)]
   least:   f64,
}

/// Gateway hooks are `READ + index` into `EVENTS`.
const READ: u32 = 100;

#[derive(Default)]
struct State {
   tracker: Tracker,
   hooks:   Vec<Subscription>,
   /// Your own channel, as last seen.
   mine:    Option<u64>,
   /// Everyone who shared it with you.
   crew:    HashSet<u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn whole(value: f64, most: f64) -> u32 {
   if value.is_finite() && value > 0.0 { value.min(most).round() as u32 } else { 0 }
}

/// Updates the crew and says where to go, if most of it moved on.
fn step(state: &mut State, me: u64, options: &Options) -> Option<(u64, u64)> {
   let seat = state.tracker.seats.find(me);
   let mine = seat.map(|(_, seat)| seat.channel);
   if mine != state.mine {
      state.mine = mine;
      state.crew.clear();
   }
   let (guild, mine) = seat.map(|(guild, seat)| (guild, seat.channel))?;
   let here: Vec<u64> = state.tracker.seats.users(mine).into_iter().filter(|user| *user != me).collect();
   state.crew.extend(here);
   let crew: Vec<Option<u64>> = state.crew.iter().map(|user| state.tracker.seats.find(*user).map(|(_, seat)| seat.channel)).collect();
   let channel = logic::target(&crew, mine, whole(options.percent, 100.0), whole(options.least, 1_000.0) as usize)?;
   // Only channels in the same server, or the same call.
   let room_guild = state.tracker.rooms.get(&channel).map_or(guild, |room| room.guild);
   (room_guild == guild).then_some((guild, channel))
}

struct FollowMajority;

#[sunbird_sdk::plugin(
   name: "Follow Majority",
   platform: "desktop",
   settings: Options,
   grants: [gateway, voice],
   description: "Moves you along when most of your voice channel moves to another channel",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for FollowMajority {
   async fn init() -> Result<(), String> {
      let mut hooks = Vec::with_capacity(EVENTS.len());
      for (index, event) in (0u32..).zip(EVENTS) {
         let hook = subscribe(READ + index, event, Filter { channel: None, guild: None, author: None }).map_err(|err| err.name().to_owned())?;
         hooks.push(hook);
      }
      STATE.with_borrow_mut(|state| state.hooks = hooks);
      Ok(())
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let Some(index) = tag.checked_sub(READ) else {
         return;
      };
      let Some(me) = current_user() else {
         return;
      };
      let json = payload.json();
      let options = Options::load();
      let target = STATE.with_borrow_mut(|state| {
         if state.tracker.read(index as usize, &json).is_empty() {
            return None;
         }
         step(state, me, &options)
      });
      let Some((guild, channel)) = target else {
         return;
      };
      if let Err(err) = voice::join((guild != 0).then_some(guild), channel).await {
         write(Level::Info, &format!("hc-follow-majority: {}", err.name()));
         toast("Follow Majority: could not move you with them");
      }
   }
}
