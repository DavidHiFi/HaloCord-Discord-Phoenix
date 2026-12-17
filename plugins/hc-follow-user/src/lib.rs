mod cache;
mod logic;
mod panel;
mod tracker;

use std::{
   cell::RefCell,
   collections::HashSet,
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use logic::{
   Auto,
   Move,
   Place as Spot,
   Rules,
   Scene,
   Shut,
   Step,
};
use panel::{
   Act,
   Entry,
   Lists,
   Panel,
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
      defer,
   },
   log::{
      Level,
      write,
   },
   settings,
   storage,
   types::Place,
   ui::{
      Action,
      Button,
      ButtonStyle,
      Choice,
      Component,
      Icon,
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
   Moved,
   Tracker,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "followUserId", title = "Following", description = "The user ID you follow. Set by the Follow User row on people; empty follows no one", default = "")]
   followed:     String,
   #[setting(key = "executeOnFollow", title = "Join them right away", description = "Make sure to be in the same VC when following a user", default = true)]
   at_once:      bool,
   #[setting(key = "onlyManualTrigger", title = "Only when I click", description = "Only trigger on indicator click", default = false)]
   manual:       bool,
   #[setting(key = "followLeave", title = "Leave with them", description = "Also leave when the followed user leaves", default = false)]
   leave:        bool,
   #[setting(key = "onlyWhenInVoice", title = "Only while I'm in voice", description = "Only follow while you are in a voice channel yourself", default = false)]
   in_only:      bool,
   #[setting(key = "snipeOnLeave", title = "Take freed seats", description = "Jump into the followed user's voice channel whenever someone leaves it, to grab their freed slot", default = false)]
   snipe:        bool,
   #[setting(key = "autoMoveBack", title = "Move back", description = "Automatically move back to the VC of the followed user when you got moved", default = false)]
   move_back:    bool,
   #[setting(key = "channelFull", title = "Wait for a seat", description = "Attempt to move you to the channel when is not full anymore", default = true)]
   freed:        bool,
   #[setting(key = "showPanelButton", title = "Panel button", description = "Show a follow management button in the user area panel", default = true)]
   panel_button: bool,
   #[setting(
      key = "showNonFriendsInVoice",
      title = "List non-friends",
      description = "Also list non-friended people who are in voice in the follow panel, so you can join or follow them",
      default = false
   )]
   others:       bool,
}

impl Options {
   fn rules(&self) -> Rules {
      Rules {
         manual:    self.manual,
         in_only:   self.in_only,
         move_back: self.move_back,
         snipe:     self.snipe,
         freed:     self.freed,
      }
   }
}

const FOLLOW: u32 = 1;
const UNFOLLOW: u32 = 2;
const PIN: u32 = 3;
const UNPIN: u32 = 4;
const BUTTON: u32 = 10;
const INDICATOR: u32 = 11;
const PANEL: u32 = 12;
const CLOSE: u32 = 13;
const REDRAW: u32 = 14;
/// Gateway hooks are `READ + index` into `EVENTS`.
const READ: u32 = 100;
/// The events that say someone moved just now, rather than who already sat where.
const LIVE: [u32; 2] = [4, 5];
/// Where the pinned people are kept.
const PINS: &str = "pinnedUsers";

/// The original's person, 24 by 24, with a green dot while you follow someone.
const PERSON: &str = r#"<path fill="currentColor" d="M12 12c2.7 0 4.8-2.1 4.8-4.8S14.7 2.4 12 2.4 7.2 4.5 7.2 7.2 9.3 12 12 12Zm0 2.4c-3.2 0-9.6 1.6-9.6 4.8v2.4h19.2v-2.4c0-3.2-6.4-4.8-9.6-4.8Z"/>"#;
const DOT: &str = r##"<circle cx="19" cy="5" r="5" fill="#23a55a"/>"##;

#[derive(Default)]
struct State {
   tracker:   Tracker,
   hooks:     Vec<Subscription>,
   rows:      Vec<Action>,
   button:    Option<(Node, Mounted)>,
   indicator: Option<(Node, Mounted)>,
   panel:     Option<Panel>,
   /// A redraw of the open panel is on its way.
   redraw:    bool,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn log(what: &str, err: &str) {
   write(Level::Info, &format!("hc-follow-user: {what}: {err}"));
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
   .inspect_err(|err| log("no menu row", err.name()))
   .ok()
}

fn my_channel(tracker: &Tracker) -> Option<u64> {
   current_user().and_then(|me| tracker.seats.find(me)).map(|(_, seat)| seat.channel)
}

fn target() -> Option<u64> {
   logic::followed(&Options::load().followed)
}

fn pins() -> String {
   storage::get(PINS).unwrap_or_default()
}

fn toggle_pin(user: u64) {
   if let Err(err) = storage::set(PINS, &logic::toggle_pin(&pins(), user)) {
      toast(&format!("Follow User: could not save your pins ({})", err.name()));
   }
}

async fn join((guild, channel): Spot) {
   let allowed = if guild == 0 { None } else { cache::permissions(guild, channel).await };
   let (people, limit) = STATE.with_borrow(|state| {
      let limit = state.tracker.rooms.get(&channel).map_or(0, |room| room.limit);
      (state.tracker.seats.users(channel).len(), limit)
   });
   match logic::shut(allowed, people, limit) {
      Some(Shut::Full) => toast("Channel is full"),
      Some(Shut::NotAllowed) => toast("Insufficient permissions to enter in the voice channel"),
      None => match voice::join((guild != 0).then_some(guild), channel).await {
         Ok(()) => toast("Followed user into a new voice channel"),
         Err(err) => {
            log("join", err.name());
            toast("Follow User: could not follow them into voice");
         },
      },
   }
}

/// Goes to `user`, or leaves when they left and `leave` says so. `clicked` says you asked.
async fn go(user: u64, leave: bool, clicked: bool) {
   let step = STATE.with_borrow(|state| {
      let theirs = state.tracker.seats.find(user).map(|(guild, seat)| (guild, seat.channel));
      logic::step(theirs, my_channel(&state.tracker), leave)
   });
   match step {
      Step::Join(spot) => join(spot).await,
      Step::Together if clicked => toast("You are already in the same channel"),
      Step::Together => {},
      Step::Leave => match voice::leave().await {
         Ok(()) => toast("Followed user left, disconnected"),
         Err(err) => {
            log("leave", err.name());
            toast("Follow User: could not leave voice");
         },
      },
      Step::Left => toast("Followed user left, but not following disconnect"),
      Step::Nowhere => toast("Followed user is not in a voice channel"),
   }
}

async fn set_followed(user: Option<u64>) {
   let text = user.map(|id| id.to_string()).unwrap_or_default();
   if !settings::set("followUserId", &settings::Value::Text(text)) {
      toast("Follow User: could not save who you follow");
      return;
   }
   place_buttons().await;
   redraw_soon();
   if let Some(user) = user
      && Options::load().at_once
   {
      go(user, false, true).await;
   }
}

fn icon_button(label: String, icon: Icon, active: bool) -> Component {
   Component::Button(Button {
      label,
      icon: Some(icon),
      style: ButtonStyle::Icon,
      active,
      disabled: false,
   })
}

/// Puts `look` in `slot`, changes what is there, or takes it away.
fn put(held: &mut Option<(Node, Mounted)>, tag: u32, slot: Slot, look: Option<&Component>) {
   let Some(look) = look else {
      *held = None;
      return;
   };
   if let Some((node, _)) = held {
      if let Err(err) = node.update(look) {
         log("button", err.name());
      }
      return;
   }
   *held = Node::create(tag, look)
      .and_then(|node| mount(slot.name(), &node).map(|mounted| (node, mounted)))
      .inspect_err(|err| log("button", err.name()))
      .ok();
}

async fn place_buttons() {
   let options = Options::load();
   let name = match logic::followed(&options.followed) {
      Some(user) => Some(cache::people(&[user]).await.remove(&user).map_or_else(|| user.to_string(), |person| person.name)),
      None => None,
   };
   let on = name.is_some();
   let label = name.as_ref().map_or_else(|| "Follow User".to_owned(), |name| format!("Following {name}"));
   let dot = if on { DOT } else { "" };
   let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{PERSON}{dot}</svg>"#);
   let button = options.panel_button.then(|| icon_button(label, Icon::Svg(svg), on));
   let indicator = name.map(|name| {
      icon_button(
         format!("Following {name} (click to trigger manually)"),
         Icon::Mana("UserMinus".to_owned()),
         true,
      )
   });
   STATE.with_borrow_mut(|state| {
      put(&mut state.button, BUTTON, Slot::AccountActions, button.as_ref());
      put(&mut state.indicator, INDICATOR, Slot::HeaderActions, indicator.as_ref());
   });
}

/// Redraws the open panel once, however many people move at the same time.
fn redraw_soon() {
   let wanted = STATE.with_borrow_mut(|state| state.panel.is_some() && !std::mem::replace(&mut state.redraw, true));
   if wanted {
      defer(REDRAW, 0);
   }
}

/// Everyone in voice, once each, with where they sit.
fn seated() -> Vec<(u64, Spot)> {
   STATE.with_borrow(|state| {
      let mut seen = HashSet::new();
      state
         .tracker
         .seats
         .all()
         .filter(|(_, user, _)| seen.insert(*user))
         .map(|(guild, user, seat)| (user, (guild, seat.channel)))
         .collect()
   })
}

async fn lists() -> Lists {
   let options = Options::load();
   let target = logic::followed(&options.followed);
   let pinned = logic::pins(&pins());
   let me = current_user();
   let friends: HashSet<u64> = cache::friends().await.into_iter().collect();
   let mut seats = seated();
   seats.retain(|(user, _)| Some(*user) != me);
   seats.sort_unstable();
   let (close, mut far): (Vec<_>, Vec<_>) = seats.iter().copied().partition(|(user, _)| friends.contains(user));
   let total = far.len();
   far.truncate(if options.others { panel::MOST } else { 0 });

   let ids: Vec<u64> = target.into_iter().chain(pinned.iter().copied()).chain(close.iter().chain(&far).map(|(user, _)| *user)).collect();
   let people = cache::people(&ids).await;
   let spot = |user: u64| seats.iter().find(|(id, _)| *id == user).map(|(_, spot)| *spot);
   let mut guilds: Vec<u64> = ids.iter().filter_map(|user| spot(*user)).map(|(guild, _)| guild).filter(|guild| *guild != 0).collect();
   guilds.sort_unstable();
   guilds.dedup();
   let guilds = cache::guilds(&guilds).await;
   let entry = |user: u64| {
      let person = people.get(&user);
      let place = spot(user).map(|(guild, channel)| {
         let room = STATE.with_borrow(|state| state.tracker.rooms.get(&channel).map(|room| room.name.clone()));
         match (room, guilds.get(&guild)) {
            (Some(room), Some(guild)) => format!("#{room} \u{2014} {guild}"),
            (Some(room), None) => format!("#{room}"),
            (None, Some(guild)) => guild.clone(),
            (None, None) => "In a call".to_owned(),
         }
      });
      Entry {
         id: user,
         name: person.map_or_else(|| format!("User {user}"), |person| person.name.clone()),
         avatar: person.map(|person| person.avatar.clone()).unwrap_or_default(),
         place,
      }
   };
   let sorted = |people: Vec<(u64, Spot)>| {
      let mut entries: Vec<Entry> = people.into_iter().map(|(user, _)| entry(user)).collect();
      entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
      entries
   };
   Lists {
      target,
      current: target.map(entry),
      pinned: pinned.into_iter().map(entry).collect(),
      friends: sorted(close),
      others: options.others.then(|| sorted(far)),
      more: if options.others { total.saturating_sub(panel::MOST) } else { 0 },
      rules: [
         ("Only when in voice", options.in_only),
         ("Join same VC on follow", options.at_once),
         ("Leave when they leave", options.leave),
         ("Auto move back", options.move_back),
         ("Snipe on leave", options.snipe),
         ("Manual trigger only", options.manual),
      ],
   }
}

async fn draw() {
   let lists = lists().await;
   STATE.with_borrow_mut(|state| {
      if let Some(panel) = &mut state.panel
         && let Err(err) = panel.draw(PANEL, &lists)
      {
         toast(&format!("Follow User: could not draw the panel ({})", err.name()));
      }
   });
}

/// Acts on people who just moved.
async fn react(moved: &[Moved]) {
   let options = Options::load();
   let (Some(target), Some(me)) = (logic::followed(&options.followed), current_user()) else {
      return;
   };
   let rules = options.rules();
   for moved in moved {
      let step = Move {
         user: moved.user,
         old:  moved.old.map(|seat| seat.channel),
         new:  moved.new.map(|seat| seat.channel),
      };
      let scene = STATE.with_borrow(|state| {
         let tracker = &state.tracker;
         Scene {
            me,
            target,
            mine: my_channel(tracker),
            theirs: tracker.seats.find(target).map(|(_, seat)| seat.channel),
            people: step.old.map_or(0, |channel| tracker.seats.users(channel).len()),
            limit: step.old.and_then(|channel| tracker.rooms.get(&channel)).map_or(0, |room| room.limit),
         }
      });
      let Some(auto) = logic::auto(step, scene, rules) else {
         continue;
      };
      if auto == Auto::Freed && free_to_join_anyway(moved).await {
         continue;
      }
      // They left a call you were not in, so there is nothing to leave.
      if moved.user == target && step.new.is_none() && scene.mine.is_some() && scene.mine != step.old {
         continue;
      }
      go(target, options.leave, false).await;
   }
}

/// Whether you could have joined the channel `moved` left even while it was full.
async fn free_to_join_anyway(moved: &Moved) -> bool {
   let Some(seat) = moved.old.filter(|_| moved.guild != 0) else {
      return false;
   };
   cache::permissions(moved.guild, seat.channel)
      .await
      .is_some_and(|bits| bits & hcs_logic::permissions::MOVE_MEMBERS != 0)
}

struct FollowUser;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, voice],
   description: "Adds Follow on people, then joins every voice channel they go to",
   version: "0.1.1",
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
      let rows = [
         row(FOLLOW, "Follow User"),
         row(UNFOLLOW, "Unfollow User"),
         row(PIN, "Pin to Follow Panel"),
         row(UNPIN, "Unpin from Follow Panel"),
      ];
      STATE.with_borrow_mut(|state| {
         state.hooks = hooks;
         state.rows = rows.into_iter().flatten().collect();
      });
      place_buttons().await;
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      place_buttons().await;
      redraw_soon();
   }

   fn menu_action_visible(tag: u32, _target: MenuTarget, id: u64) -> bool {
      if current_user() == Some(id) {
         return false;
      }
      match tag {
         FOLLOW => target() != Some(id),
         UNFOLLOW => target() == Some(id),
         PIN => !logic::pins(&pins()).contains(&id),
         _ => logic::pins(&pins()).contains(&id),
      }
   }

   async fn menu_action(tag: u32, _child: Option<u32>, _target: MenuTarget, id: u64) {
      match tag {
         FOLLOW => set_followed(Some(id)).await,
         UNFOLLOW => set_followed(None).await,
         _ => {
            toggle_pin(id);
            redraw_soon();
         },
      }
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      match (tag, event) {
         (BUTTON, UiEvent::Press) => match panel::open(PANEL, CLOSE) {
            Ok(panel) => {
               STATE.with_borrow_mut(|state| state.panel = Some(panel));
               draw().await;
            },
            Err(err) => toast(&format!("Follow User: could not open the panel ({})", err.name())),
         },
         (INDICATOR, UiEvent::Press) => {
            let options = Options::load();
            if let Some(user) = logic::followed(&options.followed) {
               go(user, options.leave, true).await;
            }
         },
         (CLOSE, UiEvent::Press) | (PANEL, UiEvent::Dismissed) => {
            STATE.with_borrow_mut(|state| state.panel = None);
         },
         (tag, UiEvent::Press) => {
            let pressed = STATE.with_borrow(|state| state.panel.as_ref()?.pressed(tag));
            match pressed {
               Some((user, Act::Join)) => go(user, false, true).await,
               Some((user, Act::Follow)) => set_followed(Some(user)).await,
               Some((_, Act::Unfollow)) => set_followed(None).await,
               Some((user, Act::Unpin)) => {
                  toggle_pin(user);
                  redraw_soon();
               },
               None => {},
            }
         },
         _ => {},
      }
   }

   async fn deferred(_tag: u32, _id: u64) {
      STATE.with_borrow_mut(|state| state.redraw = false);
      draw().await;
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let Some(index) = tag.checked_sub(READ) else {
         return;
      };
      let json = payload.json();
      let moved = STATE.with_borrow_mut(|state| state.tracker.read(index as usize, &json));
      if index == 0 {
         place_buttons().await;
      }
      if moved.is_empty() && index != 0 {
         return;
      }
      redraw_soon();
      if LIVE.contains(&index) {
         react(&moved).await;
      }
   }
}
