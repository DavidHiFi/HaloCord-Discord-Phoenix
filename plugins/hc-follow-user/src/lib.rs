mod logic;
mod tracker;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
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
   types::{
      Icon,
      Place,
   },
   ui::{
      Action,
      Button,
      ButtonStyle,
      Choice,
      Component,
      MenuAction,
      MenuTarget,
      Mounted,
      Node,
      add_menu_action,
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
   #[setting(key = "followUserId", title = "Following", description = "The user ID you follow. Set by the Follow row on people; empty follows no one", default = "")]
   followed:  String,
   #[setting(key = "executeOnFollow", title = "Join them right away", description = "When you pick Follow, join the channel they are in now", default = true)]
   at_once:   bool,
   #[setting(key = "onlyWhenInVoice", title = "Only while I'm in voice", description = "Follow them only when you are in a voice channel yourself", default = false)]
   in_only:   bool,
   #[setting(key = "followLeave", title = "Leave with them", description = "Leave voice when they leave the channel you share", default = false)]
   leave:     bool,
   #[setting(
      key = "showButton",
      title = "Button by your name",
      description = "A switch beside your mute and deafen buttons that stops following",
      default = true
   )]
   button:    bool,
}

const FOLLOW: u32 = 1;
const UNFOLLOW: u32 = 2;
/// The account row button.
const PRESS: u32 = 3;
const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="7" r="4"/><path d="M5 21v-2a7 7 0 0 1 14 0v2"/><path d="M17 11l4 4m0-4-4 4"/></svg>"#;
/// Gateway hooks are `READ + index` into `EVENTS`.
const READ: u32 = 100;

#[derive(Default)]
struct State {
   tracker: Tracker,
   hooks:   Vec<Subscription>,
   rows:    Vec<Action>,
   button:  Option<(Node, Mounted)>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn following() -> bool {
   logic::followed(&Options::load().followed).is_some()
}

fn look(on: bool) -> Component {
   Component::Button(Button {
      label:    if on {
         "Stop following"
      } else {
         "Follow User"
      }
      .to_owned(),
      icon:     Some(Icon::Svg(ICON.to_owned())),
      style:    ButtonStyle::Icon,
      active:   on,
      disabled: false,
   })
}

fn refresh() {
   let look = look(following());
   STATE.with_borrow(|state| {
      if let Some((node, _)) = &state.button {
         let _ = node.update(&look);
      }
   });
}

fn sync_button(show: bool) {
   let placed = show
      .then(|| {
         Node::create(PRESS, &look(following()))
            .and_then(|node| {
               mount(Slot::AccountActions.name(), &node).map(|mounted| (node, mounted))
            })
            .inspect_err(|err| {
               write(Level::Info, &format!("hc-follow-user: no button: {}", err.name()));
            })
            .ok()
      })
      .flatten();
   STATE.with_borrow_mut(|state| state.button = placed);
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
   refresh();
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

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag != PRESS || !matches!(event, Event::Press) {
         return;
      }
      if following() {
         set_followed(None);
         toast("Follow User: stopped following");
      } else {
         toast("Follow User: right-click someone and pick Follow first");
      }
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
         let options = Options::load();
         let rules = Rules { leave: false, in_only: options.in_only };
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
