mod logic;
mod tracker;

use std::cell::RefCell;

use logic::{
   Rules,
   Step,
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
   settings,
   ui::{
      Action,
      Choice,
      MenuAction,
      MenuTarget,
      add_menu_action,
      toast,
   },
   voice,
};
use tracker::{
   EVENTS,
   Tracker,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "followUserId", title = "Following", description = "The user ID you follow. Set by the Follow row on people; empty follows no one", default = "")]
   followed:  String,
   #[setting(key = "executeOnFollow", title = "Join them right away", description = "When you pick Follow, join the channel they are in now", default = true)]
   at_once:   bool,
   #[setting(key = "onlyWhenInVoice", title = "Only while I'm in voice", description = "Follow them only when you are in a voice channel yourself", default = false)]
   in_only:   bool,
   #[setting(key = "followLeave", title = "Leave with them", description = "Leave voice when they leave the channel you share", default = false)]
   leave:     bool,
}

const FOLLOW: u32 = 1;
const UNFOLLOW: u32 = 2;
/// Gateway hooks are `READ + index` into `EVENTS`.
const READ: u32 = 100;

#[derive(Default)]
struct State {
   tracker: Tracker,
   hooks:   Vec<Subscription>,
   rows:    Vec<Action>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn row(tag: u32, label: &str) -> Option<Action> {
   add_menu_action(tag, MenuTarget::User, &MenuAction {
      row:         Choice {
         label:  label.to_owned(),
         icon:   None,
         danger: false,
      },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   })
   .inspect_err(|err| write(Level::Info, &format!("hc-follow-user: no menu row: {}", err.name())))
   .ok()
}

fn my_channel(tracker: &Tracker) -> Option<u64> {
   current_user().and_then(|me| tracker.seats.find(me)).map(|(_, seat)| seat.channel)
}

async fn run(step: Step) {
   let result = match step {
      Step::Join { guild, channel } => voice::join((guild != 0).then_some(guild), channel).await,
      Step::Leave => voice::leave().await,
      Step::Stay => return,
   };
   if let Err(err) = result {
      write(Level::Info, &format!("hc-follow-user: {}", err.name()));
      toast("Follow User: could not follow them into voice");
   }
}

fn set_followed(user: Option<u64>) {
   let text = user.map(|id| id.to_string()).unwrap_or_default();
   if !settings::set("followUserId", &settings::Value::Text(text)) {
      toast("Follow User: could not save who you follow");
   }
}

struct FollowUser;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, voice],
   description: "Adds Follow on people, then joins every voice channel they go to",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for FollowUser {
   async fn init() -> Result<(), String> {
      let mut hooks = Vec::with_capacity(EVENTS.len());
      for (index, event) in (0u32..).zip(EVENTS) {
         let hook = subscribe(READ + index, event, Filter { channel: None, guild: None, author: None }).map_err(|err| err.name().to_owned())?;
         hooks.push(hook);
      }
      let rows = [row(FOLLOW, "Follow"), row(UNFOLLOW, "Unfollow")].into_iter().flatten().collect();
      STATE.with_borrow_mut(|state| {
         state.hooks = hooks;
         state.rows = rows;
      });
      Ok(())
   }

   fn menu_action_visible(tag: u32, _target: MenuTarget, id: u64) -> bool {
      let following = logic::followed(&Options::load().followed) == Some(id);
      if tag == FOLLOW { !following && current_user() != Some(id) } else { following }
   }

   async fn menu_action(tag: u32, _child: Option<u32>, _target: MenuTarget, id: u64) {
      if tag == UNFOLLOW {
         set_followed(None);
         toast("Stopped following");
         return;
      }
      set_followed(Some(id));
      toast("Following them into voice");
      if !Options::load().at_once {
         return;
      }
      let (seat, mine) = STATE.with_borrow(|state| (state.tracker.seats.find(id), my_channel(&state.tracker)));
      if let Some((guild, seat)) = seat {
         // Picking Follow joins at once: the only-in-voice switch gates automatic following only.
         let rules = Rules { leave: false, in_only: false };
         run(logic::step(None, Some((guild, seat.channel)), mine, rules)).await;
      }
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let Some(index) = tag.checked_sub(READ) else {
         return;
      };
      let json = payload.json();
      let (moved, mine) = STATE.with_borrow_mut(|state| (state.tracker.read(index as usize, &json), my_channel(&state.tracker)));
      let options = Options::load();
      let Some(target) = logic::followed(&options.followed) else {
         return;
      };
      let rules = Rules { leave: options.leave, in_only: options.in_only };
      for moved in moved.iter().filter(|moved| moved.user == target) {
         let old = moved.old.map(|seat| seat.channel);
         let new = moved.new.map(|seat| (moved.guild, seat.channel));
         if old == new.map(|(_, channel)| channel) {
            continue;
         }
         run(logic::step(old, new, mine, rules)).await;
      }
   }
}
