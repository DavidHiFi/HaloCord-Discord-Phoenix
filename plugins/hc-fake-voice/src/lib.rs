mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::{
   commands_handler::Outcome,
   gateway_send_handler::Verdict as SendVerdict,
   rewrite_handler::Verdict as RewriteVerdict,
   ui_handler,
};
use logic::{
   Asked,
   Call,
   Fake,
   Real,
   Signs,
   Step,
};
use sunbird::plugin::{
   commands::{
      Command,
      register,
   },
   discord_write::command as client_command,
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
      sleep,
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
      Choice,
      Component,
      Decorator,
      Glyph,
      GlyphArt,
      Mounted,
      Node,
      Piece,
      Rendered,
      Shortcut,
      add_shortcut,
      choose,
      decorate,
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
   #[setting(key = "fakeCam", title = "Fake camera", description = "Others see your camera as on while it is off", default = false)]
   video:        bool,
   #[setting(key = "autoMute", title = "Fake deafen mutes too", description = "Show you muted as well while fake deafen is on, as a real deafen does", default = true)]
   auto_mute:    bool,
   #[setting(key = "cutMicTransmission", title = "Cut mic", description = "Really mutes your mic while others still see it unmuted", default = false)]
   cut_mic:      bool,
   #[setting(key = "muteButton", title = "Mute button", description = "A fake mute switch by your name at the bottom left", default = true)]
   mute_button:  bool,
   #[setting(key = "deafenButton", title = "Deafen button", description = "A fake deafen switch by your name at the bottom left", default = true)]
   deaf_button:  bool,
   #[setting(key = "fakesButton", title = "Fakes button", description = "One button by your name that lists every fake, for switching them during a call", default = false)]
   fakes_button: bool,
   #[setting(key = "callSigns", title = "Signs in calls", description = "Draw the fake muted, deafened, camera and sharing icons on your own voice row and call tile", default = true)]
   signs:        bool,
   #[setting(key = "cameraButton", title = "Camera button", description = "A fake camera switch by your name at the bottom left", default = false)]
   video_button: bool,
   #[setting(key = "muteKeybind", title = "Fake mute keys", description = "Like ctrl+j. Needs Ctrl or Alt. Empty turns the keys off", default = "ctrl+j")]
   mute_keys:    String,
   #[setting(key = "deafenKeybind", title = "Fake deafen keys", description = "Like ctrl+l. Needs Ctrl or Alt. Empty turns the keys off", default = "ctrl+l")]
   deaf_keys:    String,
   #[setting(key = "cameraKeys", title = "Fake camera keys", description = "Like ctrl+k. Needs Ctrl or Alt. Empty turns the keys off", default = "")]
   video_keys:   String,
   #[setting(key = "fakeStream", title = "Fake screen sharing", description = "Others see you as live in your call while nothing is shared", default = false)]
   stream:        bool,
   #[setting(key = "fakeGame", title = "Fake activity", description = "Puts you in a Watch Together activity in your call, and shows it over your name outside one", default = false)]
   game:          bool,
   #[setting(key = "streamButton", title = "Screen sharing button", description = "A fake screen sharing switch by your name at the bottom left", default = false)]
   stream_button: bool,
   #[setting(key = "gameButton", title = "Activity button", description = "A fake activity switch by your name at the bottom left", default = false)]
   game_button:   bool,
   #[setting(key = "streamKeys", title = "Fake screen sharing keys", description = "Like ctrl+o. Needs Ctrl or Alt. Empty turns the keys off", default = "")]
   stream_keys:   String,
   #[setting(key = "gameKeys", title = "Fake activity keys", description = "Like ctrl+p. Needs Ctrl or Alt. Empty turns the keys off", default = "")]
   game_keys:     String,
   #[setting(key = "slashCommands", title = "Add the commands", description = "Add /fakemute, /fakedeafen, /fakedeafen_mute, /fakecamera, /fakestream and /fakegame", default = false)]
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
         Self::Video => "fakeCam",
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

   fn icon(self) -> Icon {
      match self {
         Self::Mute => Icon::Mana("MicrophoneSlash".to_owned()),
         Self::Deaf => Icon::Mana("HeadphonesSlash".to_owned()),
         Self::Video => Icon::Mana("Video".to_owned()),
         Self::Stream => Icon::Mana("ScreenArrow".to_owned()),
         Self::Game => Icon::Mana("GameController".to_owned()),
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
/// A real stream of yours starting (opcode 18) and ending (opcode 19).
const SEND_STREAM: u32 = 33;
const STREAM_START: u32 = 18;
const STREAM_END: u32 = 19;
/// Incoming presence updates, repainted for your own screen only.
const LIVE: u32 = 32;
/// Deferred: mute the real mic for a cut mic on joining a call.
const CUT: u32 = 40;
/// Deferred: the voice state changed, so match the stream, the activity and the signs to it.
const SETTLE: u32 = 41;
/// How long the old clients waited after a channel change before sending again.
const SETTLE_MS: u32 = 500;
/// Your own incoming voice state, which carries the switches to the Stream Deck plugin.
const VOICE: u32 = 34;
/// Saves and shows switches a Stream Deck key changed, outside the send hook.
const PERSIST: u32 = 42;
/// The button that lists every fake.
const FAKES: u32 = 6;
/// Your row in a voice channel and your tile in a call, by name: the SDK this builds against has no names for them yet.
const ROW: u32 = 50;
const TILE: u32 = 51;
/// Discord's grey for the signs beside a name, and white on a tile's dark badge.
const ROW_COLOR: u32 = 0xFF94_9BA4;
const TILE_COLOR: u32 = 0xFFFF_FFFF;

/// The signs drawn over your own avatar, in Discord's shapes: a slash over what is off.
const MIC_OFF: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><defs><mask id="m"><rect width="512" height="512" fill="#fff"/><path d="M40 472 472 40" stroke="#000" stroke-width="112" stroke-linecap="round"/></mask></defs><path mask="url(#m)" fill="currentColor" d="M256 24a88 88 0 0 0-88 88v128a88 88 0 0 0 176 0V112a88 88 0 0 0-88-88zM96 216a24 24 0 0 1 48 0v24a112 112 0 0 0 224 0v-24a24 24 0 0 1 48 0v24a160 160 0 0 1-136 158.2V440h56a24 24 0 0 1 0 48H176a24 24 0 0 1 0-48h56v-41.8A160 160 0 0 1 96 240z"/><path d="M40 472 472 40" fill="none" stroke="currentColor" stroke-width="48" stroke-linecap="round"/></svg>"##;
const HEADSET_OFF: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><defs><mask id="m"><rect width="512" height="512" fill="#fff"/><path d="M40 472 472 40" stroke="#000" stroke-width="112" stroke-linecap="round"/></mask></defs><path mask="url(#m)" fill="currentColor" d="M256 48C141.1 48 48 141.1 48 256v40c0 13.3-10.7 24-24 24s-24-10.7-24-24V256C0 114.6 114.6 0 256 0S512 114.6 512 256V400.1c0 48.6-39.4 88-88.1 88L313.6 488c-8.3 14.3-23.8 24-41.6 24H240c-26.5 0-48-21.5-48-48s21.5-48 48-48h32c17.8 0 33.3 9.7 41.6 24l110.4.1c22.1 0 40-17.9 40-40V256c0-114.9-93.1-208-208-208zM144 208h16c17.7 0 32 14.3 32 32V352c0 17.7-14.3 32-32 32H144c-35.3 0-64-28.7-64-64V272c0-35.3 28.7-64 64-64zm224 0c35.3 0 64 28.7 64 64v48c0 35.3-28.7 64-64 64H352c-17.7 0-32-14.3-32-32V240c0-17.7 14.3-32 32-32h16z"/><path d="M40 472 472 40" fill="none" stroke="currentColor" stroke-width="48" stroke-linecap="round"/></svg>"##;
const CAMERA: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><path fill="currentColor" d="M96 112h208a64 64 0 0 1 64 64v160a64 64 0 0 1-64 64H96a64 64 0 0 1-64-64V176a64 64 0 0 1 64-64zM400 216l62-40a12 12 0 0 1 18 10v140a12 12 0 0 1-18 10l-62-40z"/></svg>"##;
const SCREEN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><path fill="currentColor" fill-rule="evenodd" d="M80 64h352a56 56 0 0 1 56 56v216a56 56 0 0 1-56 56H80a56 56 0 0 1-56-56V120a56 56 0 0 1 56-56zM256 128 160 224h64v96h64v-96h64zM160 424h192a24 24 0 0 1 0 48H160a24 24 0 0 1 0-48z"/></svg>"##;
/// A mask, for the button that lists every fake.
const MASK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><path fill="currentColor" fill-rule="evenodd" d="M48 96c64 0 128-32 208-32s144 32 208 32v128c0 128-88 224-208 224S48 352 48 224zM112 208c16 40 88 40 104 0-32-24-72-24-104 0zM296 208c16 40 88 40 104 0-32-24-72-24-104 0zM160 320c48 64 144 64 192 0-56 24-136 24-192 0z"/></svg>"##;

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
   _streams:      Vec<SendHook>,
   fakes_button:  Option<(Node, Mounted)>,
   places:        Vec<Decorator>,
   show_signs:    bool,
   signs:         Signs,
   stream:        Option<Asked>,
   game:          Option<Asked>,
   /// One settle at a time: each waits for the client to answer.
   settling:      bool,
   /// A settle is already on its way.
   queued:        bool,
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
      let is_audio = matches!(part, Part::Mute | Part::Deaf);
      Component::Button(Button {
         label:    format!("Fake {}: {}", part.word(), if on { "on" } else { "off" }),
         icon:     Some(part.icon()),
         // On, mute and deafen show a clean danger icon without a glowing accent fill.
         style:    if on && is_audio { ButtonStyle::Danger } else { ButtonStyle::Icon },
         active:   on && !is_audio,
         disabled: false,
      })
   }

   fn refresh(&self, part: Part) {
      if let Some((node, _)) = &self.buttons[part.index()] {
         let _ = node.update(&self.look(part));
      }
      if let Some((node, _)) = &self.fakes_button {
         let _ = node.update(&self.fakes_look());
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

   fn show_fakes_button(&mut self, wanted: bool) {
      if !wanted {
         self.fakes_button = None;
         return;
      }
      if self.fakes_button.is_some() {
         return;
      }
      match Node::create(FAKES, &self.fakes_look())
         .map_err(|err| err.name().to_owned())
         .and_then(|node| mount(Slot::AccountActions.name(), &node).map(|mounted| (node, mounted)).map_err(|err| err.name().to_owned()))
      {
         Ok(held) => self.fakes_button = Some(held),
         Err(err) => write(Level::Info, &format!("hc-fake-voice: no fakes button: {err}")),
      }
   }

   /// Lit while any fake is on.
   fn fakes_look(&self) -> Component {
      Component::Button(Button {
         label:    "Fakes".to_owned(),
         icon:     Some(Icon::Svg(MASK.to_owned())),
         style:    ButtonStyle::Icon,
         active:   self.fake.any(),
         disabled: false,
      })
   }

   /// Draws `signs` if they changed.
   fn draw(&mut self, signs: Signs) {
      if self.signs == signs {
         return;
      }
      self.signs = signs;
      for place in &self.places {
         place.invalidate(current_user());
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
   let live = if matches!(part, Part::Stream | Part::Game) {
      false
   } else {
      resend().await
   };
   let call = settle().await;
   match part {
      Part::Stream | Part::Game => {
         let asked = STATE.with_borrow(|state| if matches!(part, Part::Stream) { state.stream } else { state.game });
         logic::asked_note(part.word(), on, call.map(|_| asked.is_some_and(|asked| asked.live)))
      },
      Part::Mute | Part::Deaf | Part::Video => logic::note(part.word(), on, live),
   }
}

/// Flips the cut mic, from the list of fakes.
async fn flip_cut_mic() -> String {
   let on = STATE.with_borrow_mut(|state| {
      state.fake.cut_mic = !state.fake.cut_mic;
      state.refresh(Part::Mute);
      state.fake.cut_mic
   });
   settings::set("cutMicTransmission", &settings::Value::Switch(on));
   cut_mic(on).await;
   String::from(if on { "Your mic is cut. Others still see it unmuted." } else { "Your mic is back." })
}

/// The list the fakes button opens, as a right click on the old clients' button did. The pick, flipped, as the note to show.
async fn pick() -> Option<String> {
   let rows = STATE.with_borrow(|state| {
      let word = |on| if on { "on" } else { "off" };
      let mut rows: Vec<Choice> = PARTS
         .into_iter()
         .map(|part| Choice {
            label:  format!("Fake {}: {}", part.word(), word(state.on(part))),
            icon:   Some(part.icon()),
            danger: false,
         })
         .collect();
      rows.push(Choice {
         label:  format!("Cut mic: {}", word(state.fake.cut_mic)),
         icon:   Some(Icon::Svg(MIC_OFF.to_owned())),
         danger: false,
      });
      rows
   });
   let picked = choose(Some("Fakes".to_owned()), None, rows).await? as usize;
   Some(match PARTS.get(picked) {
      Some(part) => flip(*part).await,
      None => flip_cut_mic().await,
   })
}

/// Runs one of the client's commands and says whether it took it.
async fn ask(name: &str, args: String) -> bool {
   match client_command(name.to_owned(), args).await {
      Ok(_) => true,
      Err(err) => {
         write(Level::Info, &format!("hc-fake-voice: {name} was refused: {err:?}"));
         false
      },
   }
}

/// Matches the fake stream, the fake activity and the signs to the switches and the call you are in, which it returns. Each is asked for once a call, so a refusal is not asked again over and over.
async fn settle() -> Option<Call> {
   // A settle that never finished must not hold up the rest for good.
   for _ in 0..100 {
      if !STATE.with_borrow(|state| state.settling) {
         break;
      }
      sleep(50).await;
   }
   STATE.with_borrow_mut(|state| state.settling = true);
   let call = settle_now().await;
   STATE.with_borrow_mut(|state| state.settling = false);
   call
}

async fn settle_now() -> Option<Call> {
   let voice = voice::state().await.ok().filter(|voice| voice.connected);
   let call = voice
      .as_ref()
      .and_then(|voice| voice.channel.map(|channel| Call { guild: voice.guild, channel }));
   let streaming = voice.as_ref().is_some_and(|voice| voice.streaming);
   settle_stream(call, streaming).await;
   settle_game(call).await;
   STATE.with_borrow_mut(|state| {
      let signs = match &voice {
         Some(voice) if state.show_signs => {
            let real = Real {
               mute:  voice.self_mute || voice.muted,
               deaf:  voice.self_deaf,
               video: voice.self_video,
            };
            logic::signs(state.fake, real, state.stream.is_some_and(|asked| asked.live))
         },
         _ => Signs::default(),
      };
      state.draw(signs);
   });
   call
}

/// Tells the call a stream started with nothing captured, or that it ended. The loader sends it in place of the next voice state, so each ask is followed by a resend.
async fn settle_stream(call: Option<Call>, real: bool) {
   loop {
      let (on, asked) = STATE.with_borrow(|state| (state.fake.stream, state.stream));
      let next = match logic::step(on, call, asked, real) {
         Step::Nothing => return,
         Step::Forget => None,
         Step::End(call) => {
            if let Some(me) = current_user()
               && ask("end_announced_stream", call.end_stream_args(me)).await
            {
               resend().await;
            }
            None
         },
         Step::Start(call) => {
            let live = ask("announce_stream", call.stream_args()).await && resend().await;
            Some(Asked { call, live })
         },
      };
      STATE.with_borrow_mut(|state| state.stream = next);
   }
}

/// Puts you in Watch Together in the call, or takes you out of the one this plugin started.
async fn settle_game(call: Option<Call>) {
   loop {
      let (on, asked) = STATE.with_borrow(|state| (state.fake.game, state.game));
      let next = match logic::step(on, call, asked, false) {
         Step::Nothing => return,
         Step::Forget => None,
         Step::End(call) => {
            ask("leave_activity", call.activity_args()).await;
            None
         },
         Step::Start(call) => {
            let live = ask("launch_activity", call.activity_args()).await;
            Some(Asked { call, live })
         },
      };
      STATE.with_borrow_mut(|state| state.game = next);
   }
}

/// Settles once the client has caught up with a voice state it just sent.
fn settle_soon() {
   let first = STATE.with_borrow_mut(|state| !std::mem::replace(&mut state.queued, true));
   if first {
      defer(SETTLE, 0);
   }
}

fn sign(art: &str, color: u32) -> Glyph {
   Glyph { art: GlyphArt::Svg(art.to_owned()), color: Some(color), uri: None }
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
   let live = resend().await;
   settle().await;
   logic::note("mute and deafen", on, live)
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

/// Whether the presence has to carry the fake activity. In a call Watch Together is launched for real, and Discord shows it itself.
fn game_in_presence() -> bool {
   STATE.with_borrow(|state| state.fake.game && !state.game.is_some_and(|asked| asked.live))
}

/// Puts the fake activity first in your own presence, on your own screen only.
fn paint_presence(json: &Value, me: &str) {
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
   grants: [gateway_send, discord_write, voice, rewrite],
   enabled: false,
   warning: "Changes what others see about your mic, sound, camera, screen and activity",
   description: "Look muted, deafened, on camera, sharing or in an activity while you are not",
   version: "0.4.3",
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
      match intercept_incoming(LIVE, "PRESENCE_UPDATE", all) {
         Ok(hook) => watch.push(hook),
         Err(err) => write(Level::Info, &format!("hc-fake-voice: cannot watch your status: {}", err.name())),
      }
      match intercept_incoming(VOICE, "VOICE_STATE_UPDATE", Filter { channel: None, guild: None, author: None }) {
         Ok(hook) => watch.push(hook),
         Err(err) => write(Level::Info, &format!("hc-fake-voice: the Stream Deck cannot see the switches: {}", err.name())),
      }
      let mut streams = Vec::new();
      for op in [STREAM_START, STREAM_END] {
         match intercept(SEND_STREAM, op) {
            Ok(hook) => streams.push(hook),
            Err(err) => write(Level::Info, &format!("hc-fake-voice: cannot watch real streams: {err:?}")),
         }
      }
      let mut places = Vec::new();
      for (tag, place) in [(ROW, "voice-user"), (TILE, "call-tile")] {
         match decorate(tag, place, 0) {
            Ok(held) => places.push(held),
            Err(err) => write(Level::Info, &format!("hc-fake-voice: no signs at {place}, which needs a newer HaloCord: {}", err.name())),
         }
      }
      STATE.with_borrow_mut(|state| {
         state.fake = fake_of(&options);
         state._hook = Some(hook);
         state._presence = presence_hook;
         state._watch = watch;
         state._streams = streams;
         state.places = places;
         state.show_signs = options.signs;
         state.show_fakes_button(options.fakes_button);
         for part in PARTS {
            state.show_button(part, button_wanted(&options, part));
            state.bind(part, keys_text(&options, part));
         }
         state.place_commands(options.commands);
      });
      if options.cut_mic {
         cut_mic(true).await;
      }
      if fake_of(&options).any() {
         settle_soon();
      }
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      let was = STATE.with_borrow(|state| state.fake);
      let now = fake_of(&options);
      let signs_switched = matches!(key, OptionsKey::Signs);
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
         OptionsKey::FakesButton => state.show_fakes_button(options.fakes_button),
         OptionsKey::Signs => state.show_signs = options.signs,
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
      if was.in_frame() != now.in_frame() {
         resend().await;
      }
      if was != now || signs_switched {
         settle().await;
      }
   }

   async fn deferred(tag: u32, _id: u64) {
      match tag {
         CUT => cut_mic(true).await,
         PERSIST => {
            let fake = STATE.with_borrow(|state| {
               for part in PARTS {
                  state.refresh(part);
               }
               state.fake
            });
            settings::set(Part::Mute.key(), &settings::Value::Switch(fake.mute));
            settings::set(Part::Deaf.key(), &settings::Value::Switch(fake.deaf));
            settle().await;
         },
         SETTLE => {
            sleep(SETTLE_MS).await;
            STATE.with_borrow_mut(|state| state.queued = false);
            settle().await;
         },
         _ => {},
      }
   }

   async fn ui_event(tag: u32, event: ui_handler::Event, _place: Place) {
      if !matches!(event, ui_handler::Event::Press) {
         return;
      }
      let note = if tag == FAKES {
         pick().await
      } else if let Some(part) = Part::from_tag(tag) {
         Some(flip(part).await)
      } else {
         None
      };
      if let Some(note) = note
         && Options::load().announce
      {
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
         return if game_in_presence() {
            logic::presence_rewrite(&d, fake).map_or(SendVerdict::Keep, SendVerdict::Replace)
         } else {
            SendVerdict::Keep
         };
      }
      if op == STREAM_START || op == STREAM_END {
         // Only a real stream is seen here: the loader sends a fake one past the plugins.
         STATE.with_borrow_mut(|state| {
            state.stream = if op == STREAM_START { state.stream.map(|asked| Asked { live: false, ..asked }) } else { None };
         });
         settle_soon();
         return SendVerdict::Keep;
      }
      if op != SendOp::VoiceStateUpdate.op() {
         return SendVerdict::Keep;
      }
      // A Stream Deck key rides on this frame: apply it here, so both places show one set of switches, and never let Discord see it.
      let (d, ask) = logic::take_deck(&d);
      let marked = ask.any();
      let fake = if marked {
         let fake = STATE.with_borrow_mut(|state| {
            state.fake = logic::apply_deck(state.fake, ask);
            state.fake
         });
         write(Level::Info, &format!("hc-fake-voice: the Stream Deck set fake mute {}, fake deafen {}", fake.mute, fake.deaf));
         defer(PERSIST, 0);
         fake
      } else {
         fake
      };
      let kept = || if marked { SendVerdict::Replace(d.clone()) } else { SendVerdict::Keep };
      if fake.any() || STATE.with_borrow(|state| state.stream.is_some() || state.game.is_some()) {
         settle_soon();
      }
      if fake.cut_mic && logic::joins_unmuted(&d) {
         defer(CUT, 0);
      }
      if !fake.any() {
         return kept();
      }
      logic::rewrite(&d, fake).map_or_else(kept, |frame| {
         write(Level::Info, &format!("hc-fake-voice: others are shown {}", logic::sent(&frame)));
         SendVerdict::Replace(frame)
      })
   }

   fn rewrite(tag: u32, payload: &Payload) -> RewriteVerdict {
      let Some(me) = current_user() else {
         return RewriteVerdict::Keep;
      };
      let json = payload.json();
      if tag == VOICE {
         if json.get("user_id").and_then(|id| id.text()).as_deref() == Some(me.to_string().as_str()) {
            let fake = STATE.with_borrow(|state| state.fake);
            json.set(logic::STAMP_KEY, &logic::stamp(fake));
         }
      } else if game_in_presence() {
         paint_presence(&json, &me.to_string());
      }
      RewriteVerdict::Keep
   }

   fn render(tag: u32, id: u64) -> Option<Rendered> {
      let signs = STATE.with_borrow(|state| state.signs);
      if signs == Signs::default() || current_user() != Some(id) {
         return None;
      }
      let color = if tag == TILE { TILE_COLOR } else { ROW_COLOR };
      let icons = [(signs.mute, MIC_OFF), (signs.deaf, HEADSET_OFF), (signs.video, CAMERA), (signs.stream, SCREEN)]
         .into_iter()
         .filter(|(shown, _)| *shown)
         .map(|(_, art)| sign(art, color))
         .collect();
      Some(Rendered {
         pieces: vec![Piece { text: String::new(), color: None, icons }],
         tint:   None,
      })
   }
}
