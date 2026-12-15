mod logic;
mod tracker;

use std::cell::RefCell;

use logic::{
   COOLDOWN,
   Crew,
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
   ui::toast,
   voice,
};
use tracker::{
   EVENTS,
   Moved,
   Tracker,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "threshold",
      title = "Threshold",
      description = "Percentage of your channel that has to move before you follow (50 to 100)",
      default = 75.0
   )]
   threshold: f64,
}

/// Gateway hooks are `READ + index` into `EVENTS`.
const READ: u32 = 100;

#[derive(Default)]
struct State {
   tracker:  Tracker,
   hooks:    Vec<Subscription>,
   /// Your own channel, as last seen.
   mine:     Option<u64>,
   crew:     Crew,
   cooldown: u64,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Updates the group from the people who just moved and says where to go,
/// with the channel's name, when most of it moved on.
fn step(state: &mut State, me: u64, moved: &[Moved], threshold: f64, at: u64) -> Option<(u64, u64, String)> {
   let Some((guild, mine)) = state.tracker.seats.find(me).map(|(guild, seat)| (guild, seat.channel)) else {
      state.mine = None;
      state.crew.clear();
      return None;
   };
   if state.mine != Some(mine) {
      state.mine = Some(mine);
      let here = state.tracker.seats.users(mine).into_iter().filter(|user| *user != me);
      state.crew.rebuild(here);
      return None;
   }
   for change in moved.iter().filter(|change| change.user != me) {
      state.crew.update(change.user, change.new.as_ref().map(|seat| seat.channel), mine, at);
   }
   if at < state.cooldown {
      return None;
   }
   let channel = state.crew.target(at, threshold)?;
   let room = state.tracker.rooms.get(&channel)?;
   if room.guild != guild {
      return None;
   }
   state.cooldown = at + COOLDOWN;
   Some((guild, channel, room.name.clone()))
}

struct FollowMajority;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, voice],
   description: "Automatically follows the crowd: when most of your voice channel moves somewhere else, you join them",
   version: "0.1.1",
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
      let threshold = Options::load().threshold.clamp(50.0, 100.0);
      let target = STATE.with_borrow_mut(|state| {
         let moved = state.tracker.read(index as usize, &json);
         if moved.is_empty() {
            return None;
         }
         step(state, me, &moved, threshold, now())
      });
      let Some((guild, channel, name)) = target else {
         return;
      };
      match voice::join((guild != 0).then_some(guild), channel).await {
         Ok(()) => toast(&format!("Followed group to {name}.")),
         Err(err) => write(Level::Info, &format!("hc-follow-majority: {}", err.name())),
      }
   }
}
