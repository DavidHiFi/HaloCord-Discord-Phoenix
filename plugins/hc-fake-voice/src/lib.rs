mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::{
   commands_handler::Outcome,
   gateway_send_handler::Verdict,
   ui_handler,
};
use logic::Fake;
use sunbird::plugin::{
   commands::{
      Command,
      register,
   },
   gateway_send::{
      SendHook,
      intercept,
   },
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
   #[setting(key = "autoMute", title = "Fake deafen mutes too", description = "Show you muted as well while fake deafen is on, as a real deafen does", default = false)]
   auto_mute:    bool,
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
   #[setting(key = "commands", title = "Add the commands", description = "Add /fakemute, /fakedeafen, /fakedeafen_mute and /fakecamera", default = false)]
   commands:     bool,
   #[setting(key = "announce", title = "Say when it switches", description = "Show a short note when a button, key or command flips a switch", default = true)]
   announce:     bool,
}

/// The three switches, in the order every per-switch array uses.
const PARTS: [Part; 3] = [Part::Mute, Part::Deaf, Part::Video];

#[derive(Clone, Copy)]
enum Part {
   Mute,
   Deaf,
   Video,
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
      }
   }

   const fn word(self) -> &'static str {
      match self {
         Self::Mute => "mute",
         Self::Deaf => "deafen",
         Self::Video => "camera",
      }
   }

   const fn command(self) -> &'static str {
      match self {
         Self::Mute => "fakemute",
         Self::Deaf => "fakedeafen",
         Self::Video => "fakecamera",
      }
   }

   const fn icon(self) -> &'static str {
      match self {
         Self::Mute => MIC,
         Self::Deaf => HEADPHONES,
         Self::Video => CAMERA,
      }
   }

   /// Tags: buttons 1 to 3, keys 11 to 13, commands 21 to 23, both mute and deafen 24.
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
const BOTH: u32 = 24;
const SEND: u32 = 30;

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

#[derive(Default)]
struct State {
   fake:     Fake,
   buttons:  [Option<(Node, Mounted)>; 3],
   _keys:    [Option<Mounted>; 3],
   _command: [Option<Command>; 3],
   _both:    Option<Command>,
   _hook:    Option<SendHook>,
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
      }
   }

   const fn set(&mut self, part: Part, on: bool) {
      match part {
         Part::Mute => self.fake.mute = on,
         Part::Deaf => self.fake.deaf = on,
         Part::Video => self.fake.video = on,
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

/// Flips `part`, saves it as the setting and returns the note to show. Turning fake deafen on with auto-mute on also turns fake mute on, as the old clients did.
fn flip(part: Part) -> String {
   let (on, mute_too) = STATE.with_borrow_mut(|state| {
      let on = !state.on(part);
      let mute_too = matches!(part, Part::Deaf) && on && state.fake.auto_mute;
      if matches!(part, Part::Deaf) {
         state.fake = logic::deafen_switched(state.fake, on);
         state.refresh(Part::Deaf);
         state.refresh(Part::Mute);
      } else {
         state.set(part, on);
         state.refresh(part);
      }
      (on, mute_too)
   });
   settings::set(part.key(), &settings::Value::Switch(on));
   if mute_too {
      settings::set(Part::Mute.key(), &settings::Value::Switch(true));
   }
   logic::note(part.word(), on)
}

/// Flips fake mute and fake deafen together, as `/fakedeafen_mute` did in the old clients.
fn flip_both() -> String {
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
   format!("Fake mute and deafen are now {}.", if on { "on" } else { "off" })
}

fn keys_text(options: &Options, part: Part) -> &str {
   match part {
      Part::Mute => &options.mute_keys,
      Part::Deaf => &options.deaf_keys,
      Part::Video => &options.video_keys,
   }
}

const fn button_wanted(options: &Options, part: Part) -> bool {
   match part {
      Part::Mute => options.mute_button,
      Part::Deaf => options.deaf_button,
      Part::Video => options.video_button,
   }
}

struct FakeVoice;

#[sunbird_sdk::plugin(
   settings: Options,
   grants: [gateway_send],
   enabled: false,
   warning: "Changes what others in voice see about your mic, sound and camera",
   description: "Look muted, deafened or on camera in voice while you are not",
   version: "0.1.0",
   author: "HaloCord (from TestCord's FakeMuteDeafen and FakeVoice)",
)]
impl Plugin for FakeVoice {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      let hook = intercept(SEND, SendOp::VoiceStateUpdate.op()).map_err(|err| format!("{err:?}"))?;
      STATE.with_borrow_mut(|state| {
         state.fake = Fake { mute: options.mute, deaf: options.deaf, video: options.video, auto_mute: options.auto_mute };
         state._hook = Some(hook);
         for part in PARTS {
            state.show_button(part, button_wanted(&options, part));
            state.bind(part, keys_text(&options, part));
         }
         state.place_commands(options.commands);
      });
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      STATE.with_borrow_mut(|state| match key {
         OptionsKey::Mute | OptionsKey::Deaf | OptionsKey::Video | OptionsKey::AutoMute => {
            state.fake = Fake { mute: options.mute, deaf: options.deaf, video: options.video, auto_mute: options.auto_mute };
            for part in PARTS {
               state.refresh(part);
            }
         },
         OptionsKey::MuteButton => state.show_button(Part::Mute, options.mute_button),
         OptionsKey::DeafButton => state.show_button(Part::Deaf, options.deaf_button),
         OptionsKey::VideoButton => state.show_button(Part::Video, options.video_button),
         OptionsKey::MuteKeys => state.bind(Part::Mute, &options.mute_keys),
         OptionsKey::DeafKeys => state.bind(Part::Deaf, &options.deaf_keys),
         OptionsKey::VideoKeys => state.bind(Part::Video, &options.video_keys),
         OptionsKey::Commands => state.place_commands(options.commands),
         OptionsKey::Announce => {},
      });
   }

   async fn ui_event(tag: u32, event: ui_handler::Event, _place: Place) {
      if !matches!(event, ui_handler::Event::Press) {
         return;
      }
      let Some(part) = Part::from_tag(tag) else {
         return;
      };
      let note = flip(part);
      if Options::load().announce {
         toast(&note);
      }
   }

   async fn command(tag: u32, _args: String, _place: Place) -> Outcome {
      if tag == BOTH {
         return Outcome::Reply(flip_both());
      }
      Part::from_tag(tag).map_or(Outcome::None, |part| Outcome::Reply(flip(part)))
   }

   fn gateway_send(_tag: u32, op: u32, d: String) -> Verdict {
      if op != SendOp::VoiceStateUpdate.op() {
         return Verdict::Keep;
      }
      let fake = STATE.with_borrow(|state| state.fake);
      if !fake.any() {
         return Verdict::Keep;
      }
      logic::rewrite(&d, fake).map_or(Verdict::Keep, Verdict::Replace)
   }
}
