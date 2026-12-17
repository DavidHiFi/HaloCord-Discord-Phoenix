mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::{
   commands_handler::Outcome,
   gateway_send_handler::Verdict as SendVerdict,
   rewrite_handler::Verdict as RewriteVerdict,
   ui_handler,
};
use logic::Fake;
use sunbird::plugin::{
   commands::{
      Command,
      register,
   },
   gateway::{
      Filter,
      Payload,
      Subscription,
   },
   gateway_send::{
      SendHook,
      intercept,
   },
   host::{
      current_user,
      defer,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   rewrite::intercept as intercept_incoming,
   settings,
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
      Shortcut,
      add_shortcut,
      mount,
      toast,
   },
   voice,
};
use sunbird_sdk::{
   SendOp,
   Slot,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "fakeMute", title = "Fake mute", description = "Others see you muted while your mic still works", default = false)]
   mute:         bool,
   #[setting(key = "fakeDeafen", title = "Fake deafen", description = "Others see you deafened while you still hear them", default = false)]
   deaf:         bool,
   #[setting(key = "fakeCamera", title = "Fake camera", description = "Others see your camera as on while it is off", default = false)]
   video:        bool,
   #[setting(key = "autoMute", title = "Fake deafen mutes too", description = "Show you muted as well while fake deafen is on, as a real deafen does", default = true)]
   auto_mute:    bool,
   #[setting(key = "cutMicTransmission", title = "Cut mic", description = "Really mutes your mic while others still see it unmuted", default = false)]
   cut_mic:      bool,
   #[setting(key = "muteButton", title = "Mute button", description = "A fake mute switch by your name at the bottom left", default = true)]
   mute_button:  bool,
   #[setting(key = "deafenButton", title = "Deafen button", description = "A fake deafen switch by your name at the bottom left", default = true)]
   deaf_button:  bool,
   #[setting(key = "cameraButton", title = "Camera button", description = "A fake camera switch by your name at the bottom left", default = false)]
   video_button: bool,
   #[setting(key = "muteKeys", title = "Fake mute keys", description = "Like ctrl+j. Needs Ctrl or Alt. Empty turns the keys off", default = "ctrl+j")]
   mute_keys:    String,
   #[setting(key = "deafenKeys", title = "Fake deafen keys", description = "Like ctrl+l. Needs Ctrl or Alt. Empty turns the keys off", default = "ctrl+l")]
   deaf_keys:    String,
   #[setting(key = "cameraKeys", title = "Fake camera keys", description = "Like ctrl+k. Needs Ctrl or Alt. Empty turns the keys off", default = "")]
   video_keys:   String,
   #[setting(key = "fakeStream", title = "Fake screen sharing", description = "Others see you as sharing your screen while you are not", default = false)]
   stream:        bool,
   #[setting(key = "fakeGame", title = "Fake activity", description = "Show you in a Watch Together activity while you are not in one", default = false)]
   game:          bool,
   #[setting(key = "streamButton", title = "Screen sharing button", description = "A fake screen sharing switch by your name at the bottom left", default = false)]
   stream_button: bool,
   #[setting(key = "gameButton", title = "Activity button", description = "A fake activity switch by your name at the bottom left", default = false)]
   game_button:   bool,
   #[setting(key = "streamKeys", title = "Fake screen sharing keys", description = "Like ctrl+o. Needs Ctrl or Alt. Empty turns the keys off", default = "")]
   stream_keys:   String,
   #[setting(key = "gameKeys", title = "Fake activity keys", description = "Like ctrl+p. Needs Ctrl or Alt. Empty turns the keys off", default = "")]
   game_keys:     String,
   #[setting(key = "commands", title = "Add the commands", description = "Add /fakemute, /fakedeafen, /fakedeafen_mute, /fakecamera, /fakestream and /fakegame", default = false)]
   commands:     bool,
   #[setting(key = "announce", title = "Say when it switches", description = "Show a short note when a button, key or command flips a switch", default = true)]
   announce:     bool,
}

/// The five switches, in the order every per-switch array uses.
const PARTS: [Part; 5] = [Part::Mute, Part::Deaf, Part::Video, Part::Stream, Part::Game];

#[derive(Clone, Copy)]
enum Part {
   Mute,
   Deaf,
   Video,
   Stream,
   Game,
}

impl Part {
   const fn index(self) -> usize {
      self as usize
   }

   const fn key(self) -> &'static str {
      match self {
         Self::Mute => "fakeMute",
         Self::Deaf => "fakeDeafen",
         Self::Video => "fakeCamera",
         Self::Stream => "fakeStream",
         Self::Game => "fakeGame",
      }
   }

   const fn word(self) -> &'static str {
      match self {
         Self::Mute => "mute",
         Self::Deaf => "deafen",
         Self::Video => "camera",
         Self::Stream => "screen sharing",
         Self::Game => "activity",
      }
   }

   const fn command(self) -> &'static str {
      match self {
         Self::Mute => "fakemute",
         Self::Deaf => "fakedeafen",
         Self::Video => "fakecamera",
         Self::Stream => "fakestream",
         Self::Game => "fakegame",
      }
   }

   const fn icon(self) -> &'static str {
      match self {
         Self::Mute => MIC,
         Self::Deaf => HEADPHONES,
         Self::Video => CAMERA,
         Self::Stream => SCREEN,
         Self::Game => GAMEPAD,
      }
   }

   /// Tags: buttons 1 to 5, keys 11 to 15, commands 21 to 25, both mute and deafen 26.
   const fn tag(self, base: u32) -> u32 {
      base + self as u32 + 1
   }

   fn from_tag(tag: u32) -> Option<Self> {
      PARTS.get((tag % 10).checked_sub(1)? as usize).copied()
   }
}

const BUTTONS: u32 = 0;
const KEYS: u32 = 10;
const COMMANDS: u32 = 20;
const BOTH: u32 = 26;
const SEND: u32 = 30;
const SEND_PRESENCE: u32 = 31;
/// Incoming voice and presence updates, repainted for your own screen only.
const LIVE: u32 = 32;
/// Deferred: mute the real mic for a cut mic on joining a call.
const CUT: u32 = 40;

const MIC: &str = concat!(
   r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">"#,
   r#"<path d="M12 3a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3Z"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3M3 3l18 18"/></svg>"#
);
const HEADPHONES: &str = concat!(
   r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">"#,
   r#"<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="14" width="4" height="7" rx="1"/><rect x="17" y="14" width="4" height="7" rx="1"/>"#,
   r#"<path d="M3 3l18 18"/></svg>"#
);
const CAMERA: &str = concat!(
   r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">"#,
   r#"<rect x="2" y="6" width="13" height="12" rx="2"/><path d="M15 10l6-3v10l-6-3"/></svg>"#
);
const SCREEN: &str = concat!(
   r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">"#,
   r#"<rect x="2" y="4" width="20" height="13" rx="2"/><path d="M12 8v5M9.5 10.5L12 8l2.5 2.5M8 21h8M12 17v4"/></svg>"#
);
const GAMEPAD: &str = concat!(
   r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">"#,
   r#"<path d="M6 9h12a4 4 0 0 1 4 4v2a3 3 0 0 1-5.6 1.6L15 15H9l-1.4 1.6A3 3 0 0 1 2 15v-2a4 4 0 0 1 4-4Z"/><path d="M7 12v3M5.5 13.5h3"/><circle cx="16" cy="11.5" r="0.6"/><circle cx="18.5" cy="14" r="0.6"/></svg>"#
);

#[derive(Default)]
struct State {
   fake:          Fake,
   buttons:       [Option<(Node, Mounted)>; 5],
   _keys:         [Option<Mounted>; 5],
   _command:      [Option<Command>; 5],
   _both:         Option<Command>,
   _hook:         Option<SendHook>,
   _presence:     Option<SendHook>,
   _watch:        Vec<Subscription>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

impl State {
   const fn on(&self, part: Part) -> bool {
      match part {
         Part::Mute => self.fake.mute,
         Part::Deaf => self.fake.deaf,
         Part::Video => self.fake.video,
         Part::Stream => self.fake.stream,
         Part::Game => self.fake.game,
      }
   }

   const fn set(&mut self, part: Part, on: bool) {
      match part {
         Part::Mute => self.fake.mute = on,
         Part::Deaf => self.fake.deaf = on,
         Part::Video => self.fake.video = on,
         Part::Stream => self.fake.stream = on,
         Part::Game => self.fake.game = on,
      }
   }

   fn look(&self, part: Part) -> Component {
      let on = self.on(part);
      Component::Button(Button {
         label:    format!("Fake {}: {}", part.word(), if on { "on" } else { "off" }),
         icon:     Some(Icon::Svg(part.icon().to_owned())),
         style:    ButtonStyle::Icon,
         active:   on,
         disabled: false,
      })
   }

   fn refresh(&self, part: Part) {
      if let Some((node, _)) = &self.buttons[part.index()] {
         let _ = node.update(&self.look(part));
      }
   }

   fn show_button(&mut self, part: Part, wanted: bool) {
      let slot = &mut self.buttons[part.index()];
      if !wanted {
         *slot = None;
         return;
      }
      if slot.is_some() {
         return;
      }
      let look = self.look(part);
      match Node::create(part.tag(BUTTONS), &look)
         .map_err(|err| err.name().to_owned())
         .and_then(|node| mount(Slot::AccountActions.name(), &node).map(|mounted| (node, mounted)).map_err(|err| err.name().to_owned()))
      {
         Ok(held) => self.buttons[part.index()] = Some(held),
         Err(err) => write(Level::Info, &format!("hc-fake-voice: no {} button: {err}", part.word())),
      }
   }

   fn bind(&mut self, part: Part, text: &str) {
      self._keys[part.index()] = None;
      if text.trim().is_empty() {
         return;
      }
      let Some(keys) = logic::shortcut(text) else {
         toast(&format!("Fake Voice: \"{text}\" is not a key combination. Use one like ctrl+j"));
         return;
      };
      let shortcut = Shortcut { key: keys.key, ctrl: keys.ctrl, shift: keys.shift, alt: keys.alt };
      match add_shortcut(part.tag(KEYS), &shortcut) {
         Ok(mounted) => self._keys[part.index()] = Some(mounted),
         Err(err) => write(Level::Info, &format!("hc-fake-voice: no {} keys: {}", part.word(), err.name())),
      }
   }

   fn place_commands(&mut self, wanted: bool) {
      self._both = None;
      for part in PARTS {
         self._command[part.index()] = None;
         if !wanted {
            continue;
         }
         let about = format!("Switch fake {} on or off", part.word());
         match register(part.tag(COMMANDS), part.command(), &about, None) {
            Ok(command) => self._command[part.index()] = Some(command),
            Err(err) => write(Level::Info, &format!("hc-fake-voice: no /{}: {err:?}", part.command())),
         }
      }
      if wanted {
         match register(BOTH, "fakedeafen_mute", "Switch fake mute and deafen on or off together", None) {
            Ok(command) => self._both = Some(command),
            Err(err) => write(Level::Info, &format!("hc-fake-voice: no /fakedeafen_mute: {err:?}")),
         }
      }
   }
}

/// Flips `part`, saves it as the setting, shows it to the call and returns the note to show. With auto-mute on, fake mute follows fake deafen both ways, as the old clients did.
async fn flip(part: Part) -> String {
   let (on, mute_follows) = STATE.with_borrow_mut(|state| {
      let on = !state.on(part);
      let mute_follows = matches!(part, Part::Deaf) && state.fake.auto_mute;
      if matches!(part, Part::Deaf) {
         state.fake = logic::deafen_switched(state.fake, on);
         state.refresh(Part::Deaf);
         state.refresh(Part::Mute);
      } else {
         state.set(part, on);
         state.refresh(part);
      }
      (on, mute_follows)
   });
   settings::set(part.key(), &settings::Value::Switch(on));
   if mute_follows {
      settings::set(Part::Mute.key(), &settings::Value::Switch(on));
   }
   if matches!(part, Part::Game) {
      logic::game_note(on)
   } else {
      logic::note(part.word(), on, resend().await)
   }
}

/// Flips fake mute and fake deafen together, as `/fakedeafen_mute` did in the old clients.
async fn flip_both() -> String {
   let on = STATE.with_borrow_mut(|state| {
      let on = !(state.fake.mute && state.fake.deaf);
      state.set(Part::Mute, on);
      state.set(Part::Deaf, on);
      state.refresh(Part::Mute);
      state.refresh(Part::Deaf);
      on
   });
   settings::set(Part::Mute.key(), &settings::Value::Switch(on));
   settings::set(Part::Deaf.key(), &settings::Value::Switch(on));
   logic::note("mute and deafen", on, resend().await)
}

const fn fake_of(options: &Options) -> Fake {
   Fake {
      mute:      options.mute,
      deaf:      options.deaf,
      video:     options.video,
      stream:    options.stream,
      game:      options.game,
      auto_mute: options.auto_mute,
      cut_mic:   options.cut_mic,
   }
}

/// Makes the client send its voice state again, so the call sees the switches now rather than at the next change. Flips a real switch and puts it straight back, picked so a closed mic never opens; the rewrite covers both frames. `false` when not in a call.
async fn resend() -> bool {
   let Ok(state) = voice::state().await else {
      return false;
   };
   if !state.connected {
      return false;
   }
   let done = match logic::nudge(state.self_mute, state.self_deaf) {
      logic::Nudge::Deafen => voice::set_self_deaf(!state.self_deaf).await.is_ok() && voice::set_self_deaf(state.self_deaf).await.is_ok(),
      logic::Nudge::Mute => voice::set_self_mute(!state.self_mute).await.is_ok() && voice::set_self_mute(state.self_mute).await.is_ok(),
   };
   if !done {
      write(Level::Info, "hc-fake-voice: the voice engine refused the resend");
   }
   done
}

/// Mutes or unmutes the real mic as the cut mic switch says, when in a call.
async fn cut_mic(on: bool) {
   if let Ok(state) = voice::state().await
      && state.connected
      && !state.self_deaf
      && state.self_mute != on
   {
      let _ = voice::set_self_mute(on).await;
   }
}

fn keys_text(options: &Options, part: Part) -> &str {
   match part {
      Part::Mute => &options.mute_keys,
      Part::Deaf => &options.deaf_keys,
      Part::Video => &options.video_keys,
      Part::Stream => &options.stream_keys,
      Part::Game => &options.game_keys,
   }
}

const fn button_wanted(options: &Options, part: Part) -> bool {
   match part {
      Part::Mute => options.mute_button,
      Part::Deaf => options.deaf_button,
      Part::Video => options.video_button,
      Part::Stream => options.stream_button,
      Part::Game => options.game_button,
   }
}

/// Repaints your own voice state on your own screen: the signs over your avatar follow the switches, while the real state carries on underneath.
fn paint_voice(json: &Value, me: &str, fake: Fake) {
   if json.get("user_id").and_then(|id| id.text()).as_deref() != Some(me) {
      return;
   }
   if fake.shows_mute() {
      json.set("self_mute", "true");
   }
   if fake.deaf {
      json.set("self_deaf", "true");
   }
   if fake.video {
      json.set("self_video", "true");
   }
   if fake.stream {
      json.set("self_stream", "true");
   }
}

/// Repaints every voice state in a batch update that is yours.
fn paint_batch(json: &Value, me: &str, fake: Fake) {
   match json.get("voice_states") {
      Some(states) => {
         for state in states.items() {
            paint_voice(&state, me, fake);
         }
      },
      None => {
         for state in json.items() {
            paint_voice(&state, me, fake);
         }
      },
   }
}

/// Repaints your own voice state inside a passive update, which carries other servers' voice changes as deltas.
fn paint_passive(json: &Value, me: &str, fake: Fake) {
   if let Some(states) = json.get("updated_voice_states") {
      for state in states.items() {
         paint_voice(&state, me, fake);
      }
   }
}

/// Puts the fake activity first in your own presence, on your own screen only.
fn paint_presence(json: &Value, me: &str, fake: Fake) {
   if !fake.game {
      return;
   }
   let mine = json.get("user").and_then(|user| user.get("id")).and_then(|id| id.text());
   if mine.as_deref() != Some(me) {
      return;
   }
   let current = json.get("activities").map_or_else(|| String::from("null"), |activities| activities.to_text());
   json.set("activities", &logic::prepend_activity(&current));
}

struct FakeVoice;

#[sunbird_sdk::plugin(
   settings: Options,
   grants: [gateway_send, voice, rewrite],
   enabled: false,
   warning: "Changes what others see about your mic, sound, camera, screen and activity",
   description: "Look muted, deafened, on camera, sharing or in an activity while you are not",
   version: "0.3.1",
   author: "HaloCord (from TestCord's FakeMuteDeafen and FakeVoice)",
)]
impl Plugin for FakeVoice {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      let hook = intercept(SEND, SendOp::VoiceStateUpdate.op()).map_err(|err| format!("{err:?}"))?;
      let presence_hook = match intercept(SEND_PRESENCE, SendOp::PresenceUpdate.op()) {
         Ok(hook) => Some(hook),
         Err(err) => {
            write(Level::Info, &format!("hc-fake-voice: no presence send hook: {err:?}"));
            None
         },
      };
      let mut watch = Vec::new();
      let all = Filter { channel: None, guild: None, author: None };
      for event in ["VOICE_STATE_UPDATE", "VOICE_STATE_UPDATE_BATCH", "PRESENCE_UPDATE", "PASSIVE_UPDATE_V2"] {
         match intercept_incoming(LIVE, event, all) {
            Ok(hook) => watch.push(hook),
            Err(err) => write(Level::Info, &format!("hc-fake-voice: cannot watch {event}: {}", err.name())),
         }
      }
      STATE.with_borrow_mut(|state| {
         state.fake = fake_of(&options);
         state._hook = Some(hook);
         state._presence = presence_hook;
         state._watch = watch;
         for part in PARTS {
            state.show_button(part, button_wanted(&options, part));
            state.bind(part, keys_text(&options, part));
         }
         state.place_commands(options.commands);
      });
      if options.cut_mic {
         cut_mic(true).await;
      }
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      let was = STATE.with_borrow(|state| state.fake);
      let now = fake_of(&options);
      STATE.with_borrow_mut(|state| match key {
         OptionsKey::Mute
         | OptionsKey::Deaf
         | OptionsKey::Video
         | OptionsKey::Stream
         | OptionsKey::Game
         | OptionsKey::AutoMute
         | OptionsKey::CutMic => {
            state.fake = now;
            for part in PARTS {
               state.refresh(part);
            }
         },
         OptionsKey::MuteButton => state.show_button(Part::Mute, options.mute_button),
         OptionsKey::DeafButton => state.show_button(Part::Deaf, options.deaf_button),
         OptionsKey::VideoButton => state.show_button(Part::Video, options.video_button),
         OptionsKey::StreamButton => state.show_button(Part::Stream, options.stream_button),
         OptionsKey::GameButton => state.show_button(Part::Game, options.game_button),
         OptionsKey::MuteKeys => state.bind(Part::Mute, &options.mute_keys),
         OptionsKey::DeafKeys => state.bind(Part::Deaf, &options.deaf_keys),
         OptionsKey::VideoKeys => state.bind(Part::Video, &options.video_keys),
         OptionsKey::StreamKeys => state.bind(Part::Stream, &options.stream_keys),
         OptionsKey::GameKeys => state.bind(Part::Game, &options.game_keys),
         OptionsKey::Commands => state.place_commands(options.commands),
         OptionsKey::Announce => {},
      });
      if was.cut_mic != now.cut_mic {
         cut_mic(now.cut_mic).await;
      }
      if (Fake { game: false, ..was }) != (Fake { game: false, ..now }) {
         resend().await;
      }
   }

   async fn deferred(tag: u32, _id: u64) {
      if tag == CUT {
         cut_mic(true).await;
      }
   }

   async fn ui_event(tag: u32, event: ui_handler::Event, _place: Place) {
      if !matches!(event, ui_handler::Event::Press) {
         return;
      }
      let Some(part) = Part::from_tag(tag) else {
         return;
      };
      let note = flip(part).await;
      if Options::load().announce {
         toast(&note);
      }
   }

   async fn command(tag: u32, _args: String, _place: Place) -> Outcome {
      if tag == BOTH {
         return Outcome::Reply(flip_both().await);
      }
      match Part::from_tag(tag) {
         Some(part) => Outcome::Reply(flip(part).await),
         None => Outcome::None,
      }
   }

   fn gateway_send(_tag: u32, op: u32, d: String) -> SendVerdict {
      let fake = STATE.with_borrow(|state| state.fake);
      if op == SendOp::PresenceUpdate.op() {
         return if fake.game {
            logic::presence_rewrite(&d, fake).map_or(SendVerdict::Keep, SendVerdict::Replace)
         } else {
            SendVerdict::Keep
         };
      }
      if op != SendOp::VoiceStateUpdate.op() {
         return SendVerdict::Keep;
      }
      if fake.cut_mic && logic::joins_unmuted(&d) {
         defer(CUT, 0);
      }
      if !fake.any() {
         return SendVerdict::Keep;
      }
      logic::rewrite(&d, fake).map_or(SendVerdict::Keep, |frame| {
         write(Level::Info, &format!("hc-fake-voice: others are shown {}", logic::sent(&frame)));
         SendVerdict::Replace(frame)
      })
   }

   fn rewrite(_tag: u32, payload: &Payload) -> RewriteVerdict {
      let fake = STATE.with_borrow(|state| state.fake);
      if !fake.any() {
         return RewriteVerdict::Keep;
      }
      let Some(me) = current_user().map(|id| id.to_string()) else {
         return RewriteVerdict::Keep;
      };
      let json = payload.json();
      match payload.event().as_str() {
         "VOICE_STATE_UPDATE" => paint_voice(&json, &me, fake),
         "VOICE_STATE_UPDATE_BATCH" => paint_batch(&json, &me, fake),
         "PASSIVE_UPDATE_V2" => paint_passive(&json, &me, fake),
         "PRESENCE_UPDATE" => paint_presence(&json, &me, fake),
         _ => {},
      }
      RewriteVerdict::Keep
   }
}
