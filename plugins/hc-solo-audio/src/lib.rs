mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::current_user,
   json::Value,
   log::{
      Level,
      write,
   },
   settings,
   storage,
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
use sunbird_sdk::{
   Event,
   Slot,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "button",
      title = "Solo button in the account row",
      description = "A headphones button in your account row, during a call while your Solo group has people in it, or while soloing. It solos your group, and pressed again you hear everyone",
      default = true
   )]
   button: bool,
   #[setting(
      key = "group",
      title = "Solo group",
      description = "The people the button solos together: their user ids, separated by commas. Add to Solo group and Remove from Solo group on people set it",
      default = ""
   )]
   group:  String,
}

const SOLO: u32 = 1;
const STOP: u32 = 2;
const ADD: u32 = 3;
const REMOVE: u32 = 4;
const BUTTON: u32 = 5;
const VOICE: u32 = 6;
/// The call a group solo runs in and who it muted, kept so a restart can still hear them again.
const MUTED_KEY: &str = "group-muted";
const HEADPHONES: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 3a9 9 0 0 0-9 9v6a3 3 0 0 0 3 3h1a2 2 0 0 0 2-2v-4a2 2 0 0 0-2-2H5v-1a7 7 0 0 1 14 0v1h-2a2 2 0 0 0-2 2v4a2 2 0 0 0 2 2h1a3 3 0 0 0 3-3v-6a9 9 0 0 0-9-9z"/></svg>"#;

/// What solo is doing now.
#[derive(Clone, PartialEq, Eq)]
enum Mode {
   Off,
   /// One person, through the voice engine's own solo.
   One(u64),
   /// The group, in the voice channel it started in, with who this plugin muted for it.
   Group { channel: u64, muted: Vec<u64> },
}

struct Shown {
   node:     Node,
   _mounted: Mounted,
}

thread_local! {
   static MODE: RefCell<Mode> = const { RefCell::new(Mode::Off) };
   static ROWS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
   static HOOKS: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
   static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
   /// The account's own voice channel, from the voice engine and its voice state updates.
   static MINE: Cell<Option<u64>> = const { Cell::new(None) };
   /// One solo action at a time: every change to who is muted runs while this is held.
   static BUSY: Cell<bool> = const { Cell::new(false) };
   /// The account changed calls while an action ran: the group solo ends after it.
   static PENDING_STOP: Cell<bool> = const { Cell::new(false) };
   /// The group changed while an action ran: its members are heard again after it.
   static PENDING_HEAR: Cell<bool> = const { Cell::new(false) };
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
   .inspect_err(|err| write(Level::Info, &format!("hc-solo-audio: no menu row: {}", err.name())))
   .ok()
}

fn failed(err: &voice::VoiceError) {
   let note = match err {
      voice::VoiceError::NotConnected => "Solo Audio: join a voice channel first",
      voice::VoiceError::NotOnThisPlatform => "Solo Audio works in the desktop app only",
      _ => "Solo Audio: the voice engine said no",
   };
   toast(note);
}

fn mode() -> Mode {
   MODE.with_borrow(Clone::clone)
}

/// Sets the mode, keeping a group solo's call and muted list in storage while it holds anyone.
fn set_mode(mode: Mode) {
   match &mode {
      Mode::Group { channel, muted } if !muted.is_empty() => {
         if storage::set(MUTED_KEY, &logic::encode(*channel, muted)).is_err() {
            write(Level::Warn, "hc-solo-audio: could not keep who the group solo muted");
         }
      },
      _ => storage::delete(MUTED_KEY),
   }
   MODE.set(mode);
   place_button();
}

/// Adds `user` to the running group solo's muted list.
fn record(user: u64) {
   if let Mode::Group { channel, mut muted } = mode() {
      if !muted.contains(&user) {
         muted.push(user);
      }
      set_mode(Mode::Group { channel, muted });
   }
}

fn look(soloing: bool) -> Component {
   Component::Button(Button {
      label:    if soloing { "Stop solo" } else { "Solo your group" }.to_owned(),
      icon:     Some(Icon::Svg(HEADPHONES.to_owned())),
      style:    ButtonStyle::Icon,
      active:   soloing,
      disabled: false,
   })
}

/// Shows, updates or takes down the account row button to match the mode and the call.
fn place_button() {
   let options = Options::load();
   let soloing = mode() != Mode::Off;
   let wanted = logic::button_shown(options.button, soloing, MINE.get().is_some(), logic::group(&options.group).len());
   let shown = SHOWN.with_borrow(Option::is_some);
   if !wanted {
      SHOWN.set(None);
      return;
   }
   if shown {
      SHOWN.with_borrow(|shown| {
         if let Some(shown) = shown {
            let _ = shown.node.update(&look(soloing));
         }
      });
      return;
   }
   let placed = Node::create(BUTTON, &look(soloing)).and_then(|node| Ok((mount(Slot::AccountActions.name(), &node)?, node)));
   match placed {
      Ok((mounted, node)) => SHOWN.set(Some(Shown { node, _mounted: mounted })),
      Err(err) => write(Level::Info, &format!("hc-solo-audio: no account row button: {}", err.name())),
   }
}

/// Hears everyone again: the voice engine's solo, or each person the group solo muted. Whatever
/// could not be undone stays, so Stop can be tried again.
async fn stop() -> Result<usize, voice::VoiceError> {
   match mode() {
      Mode::Off => Ok(0),
      Mode::One(_) => {
         let changed = voice::solo(None).await?;
         set_mode(Mode::Off);
         Ok(changed.len())
      },
      Mode::Group { channel, muted } => {
         let mut left = Vec::new();
         let mut unmuted = 0;
         let mut error = None;
         for user in muted {
            match voice::set_local_mute(user, false).await {
               Ok(()) => unmuted += 1,
               Err(err) => {
                  left.push(user);
                  error = Some(err);
               },
            }
         }
         set_mode(if left.is_empty() { Mode::Off } else { Mode::Group { channel, muted: left } });
         error.map_or(Ok(unmuted), Err)
      },
   }
}

/// Mutes everyone in the call but the group, on this device, leaving anyone muted by hand alone.
/// Each person's mute is read right before it is set, and the group is read again for each.
async fn solo_group() {
   if logic::group(&Options::load().group).is_empty() {
      toast("Solo Audio: add people to your Solo group first (right-click someone)");
      return;
   }
   let channel = match voice::state().await {
      Ok(state) if state.connected => state.channel,
      Ok(_) => None,
      Err(err) => {
         failed(&err);
         return;
      },
   };
   let Some(channel) = channel else {
      failed(&voice::VoiceError::NotConnected);
      return;
   };
   MINE.set(Some(channel));
   let people = match voice::participants(None).await {
      Ok(people) => people,
      Err(err) => {
         failed(&err);
         return;
      },
   };
   let me = current_user();
   set_mode(Mode::Group { channel, muted: Vec::new() });
   let mut count = 0;
   for person in &people {
      if !logic::outsider(person.user, me, &logic::group(&Options::load().group)) {
         continue;
      }
      // Someone whose mute can't be read is left alone.
      if voice::local_mute(person.user).await != Ok(false) || voice::set_local_mute(person.user, true).await.is_err() {
         continue;
      }
      record(person.user);
      count += 1;
   }
   let group = logic::group(&Options::load().group);
   let heard = people.iter().filter(|person| group.contains(&person.user)).count();
   toast(&logic::group_note(count, heard));
}

async fn solo_one(id: u64) {
   if mode() != Mode::Off
      && let Err(err) = stop().await
   {
      // What the last solo muted could not all be heard again; Stop stays to try once more.
      failed(&err);
      return;
   }
   match voice::solo(Some(id)).await {
      Ok(changed) => {
         set_mode(Mode::One(id));
         toast(&logic::solo_note(changed.len()));
      },
      Err(err) => {
         set_mode(Mode::Off);
         failed(&err);
      },
   }
}

/// Hears again anyone the group solo muted who is now in the group.
async fn hear_group() {
   let Mode::Group { muted, .. } = mode() else {
      return;
   };
   let group = logic::group(&Options::load().group);
   for user in muted.into_iter().filter(|user| group.contains(user)) {
      if voice::set_local_mute(user, false).await.is_ok()
         && let Mode::Group { channel, muted } = mode()
      {
         set_mode(Mode::Group { channel, muted: muted.into_iter().filter(|&other| other != user).collect() });
      }
   }
}

/// Ends a group solo whose call the account is no longer in: local mutes stay after a call, so
/// the people it muted are heard again.
async fn end_if_moved() {
   let Mode::Group { channel, .. } = mode() else {
      return;
   };
   if MINE.get() == Some(channel) {
      return;
   }
   match stop().await {
      Ok(count) => toast(&logic::stop_note(count)),
      Err(_) => write(Level::Info, "hc-solo-audio: out of the solo's call; some people stay muted until Stop is pressed"),
   }
}

/// Lets go of BUSY after an action, first running whatever came up meanwhile.
async fn finish() {
   loop {
      if PENDING_STOP.take() {
         end_if_moved().await;
      } else if PENDING_HEAR.take() {
         hear_group().await;
      } else {
         break;
      }
   }
   BUSY.set(false);
}

/// Runs `hear_group` now, or after the action running now.
async fn hear_group_soon() {
   if BUSY.replace(true) {
      PENDING_HEAR.set(true);
      return;
   }
   hear_group().await;
   finish().await;
}

fn set_group(text: String) {
   if !settings::set("group", &settings::Value::Text(text)) {
      toast("Solo Audio: could not save your Solo group");
   }
   place_button();
}

fn id(json: &Value, field: &str) -> Option<u64> {
   let value = json.get(field)?;
   value.unsigned().or_else(|| value.text()?.parse().ok())
}

/// A voice state update: follows the account's own channel, ends the group solo once the account
/// leaves its call, and mutes newcomers to that call while it runs.
async fn voice_moved(json: &Value) {
   let Some(user) = id(json, "user_id") else {
      return;
   };
   let channel = id(json, "channel_id");
   let me = current_user();
   if Some(user) == me {
      MINE.set(channel);
      place_button();
      let moved = matches!(mode(), Mode::Group { channel: solo, .. } if Some(solo) != channel);
      if !moved {
         return;
      }
      if BUSY.replace(true) {
         PENDING_STOP.set(true);
         return;
      }
      end_if_moved().await;
      finish().await;
      return;
   }
   // A newcomer while another action runs is left heard, the safe side.
   let Mode::Group { channel: solo, muted } = mode() else {
      return;
   };
   let active = (MINE.get() == Some(solo)).then_some(solo);
   if !logic::mutes_newcomer(user, channel, active, me, &logic::group(&Options::load().group), &muted) || BUSY.replace(true) {
      return;
   }
   if voice::local_mute(user).await == Ok(false) && voice::set_local_mute(user, true).await.is_ok() {
      record(user);
   }
   finish().await;
}

struct SoloAudio;

#[sunbird_sdk::plugin(
   name: "Solo Audio",
   platform: "desktop",
   settings: Options,
   grants: [voice, gateway],
   description: "Adds Solo on people in your voice channel, which mutes everyone else for you only, and a button that solos a group of people",
   version: "0.2.0",
   author: "DavidHiFi",
)]
impl Plugin for SoloAudio {
   async fn init() -> Result<(), String> {
      let rows = [row(SOLO, "Solo"), row(STOP, "Stop solo"), row(ADD, "Add to Solo group"), row(REMOVE, "Remove from Solo group")]
         .into_iter()
         .flatten()
         .collect();
      ROWS.with_borrow_mut(|held| *held = rows);
      let all = Filter { channel: None, guild: None, author: None };
      match subscribe(VOICE, Event::VoiceStateUpdate.name(), all) {
         Ok(hook) => HOOKS.set(vec![hook]),
         Err(err) => write(Level::Info, &format!("hc-solo-audio: no voice state updates: {}", err.name())),
      }
      if let Ok(state) = voice::state().await {
         MINE.set(state.channel.filter(|_| state.connected));
      }
      // A group solo from before a restart may still have people muted: carry on with it in its
      // own call, or hear them again when the account is elsewhere now.
      if let Some((channel, muted)) = storage::get(MUTED_KEY).and_then(|text| logic::decode(&text))
         && !muted.is_empty()
      {
         MODE.set(Mode::Group { channel, muted });
         BUSY.set(true);
         end_if_moved().await;
         finish().await;
      }
      place_button();
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, _settings: Options) {
      place_button();
      if matches!(key, OptionsKey::Group) {
         hear_group_soon().await;
      }
   }

   fn menu_action_visible(tag: u32, _target: MenuTarget, id: u64) -> bool {
      let me = current_user() == Some(id);
      match tag {
         SOLO => mode() != Mode::One(id) && !me,
         STOP => mode() != Mode::Off,
         ADD => !me && !logic::group(&Options::load().group).contains(&id),
         REMOVE => logic::group(&Options::load().group).contains(&id),
         _ => false,
      }
   }

   async fn menu_action(tag: u32, _child: Option<u32>, _target: MenuTarget, id: u64) {
      match tag {
         ADD => {
            set_group(logic::with(&Options::load().group, id));
            toast("Added to your Solo group");
            // Someone the group solo muted is heard once they join the group.
            hear_group_soon().await;
         },
         REMOVE => {
            set_group(logic::without(&Options::load().group, id));
            toast("Removed from your Solo group");
         },
         STOP if !BUSY.replace(true) => {
            match stop().await {
               Ok(count) => toast(&logic::stop_note(count)),
               Err(err) => failed(&err),
            }
            finish().await;
         },
         SOLO if !BUSY.replace(true) => {
            solo_one(id).await;
            finish().await;
         },
         _ => {},
      }
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      if tag != BUTTON || !matches!(event, UiEvent::Press) || BUSY.replace(true) {
         return;
      }
      if mode() == Mode::Off {
         solo_group().await;
      } else {
         match stop().await {
            Ok(count) => toast(&logic::stop_note(count)),
            Err(err) => failed(&err),
         }
      }
      finish().await;
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      if tag == VOICE {
         voice_moved(&payload.json()).await;
      }
   }
}
