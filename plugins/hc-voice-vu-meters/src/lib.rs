mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use exports::sunbird::plugin::ui_handler::Event;
use logic::{
   Meter,
   Surface,
   Who,
};
use sunbird::plugin::{
   host::now,
   settings,
   types::{
      Icon,
      Place,
   },
   ui::{
      Button,
      ButtonStyle,
      Component,
      Decorator,
      Glyph,
      GlyphArt,
      Mounted,
      Node,
      Panel,
      PanelButton,
      PanelProgress,
      Piece,
      Rendered,
      UserPanel,
      add_user_panel,
      decorate,
      mount,
      toast,
   },
   voice::{
      self,
      Level,
      LevelWatch,
   },
};
use sunbird_sdk::{
   Decoration,
   Slot,
};

const LEVELS: u32 = 1;
const NAMES: u32 = 2;
const CHANNEL: u32 = 3;
const TOGGLE: u32 = 4;
const RESET: u32 = 5;
const HIDE: u32 = 6;
/// How often the plugin asks whether the account is deafened.
const STATE_EVERY_MS: u64 = 1000;
/// The meter beside a name, three times as wide as tall.
const WIDTH: u32 = 30;
const METER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M3 14h3v7H3zm5-4h3v11H8zm5-6h3v17h-3zm5 9h3v8h-3z"/></svg>"#;

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Rate {
   #[choice(value = "15", label = "15 FPS")]
   Fps15,
   #[choice(value = "24", label = "24 FPS")]
   Fps24,
   #[choice(value = "30", label = "30 FPS")]
   Fps30,
   #[choice(value = "60", label = "60 FPS (Sunbird draws 30 at most)")]
   Fps60,
}

impl Rate {
   const fn fps(self) -> u32 {
      match self {
         Self::Fps15 => 15,
         Self::Fps24 => 24,
         Self::Fps30 => 30,
         Self::Fps60 => 60,
      }
   }
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Users {
   #[choice(value = "all", label = "Everyone")]
   All,
   #[choice(value = "self", label = "Only you")]
   Me,
   #[choice(value = "others", label = "Only others")]
   Others,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Surfaces {
   #[choice(value = "voice", label = "Voice only")]
   Voice,
   #[choice(value = "streams", label = "Screen shares only")]
   Streams,
   #[choice(value = "both", label = "Both")]
   Both,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showMeters",
      title = "Show meters",
      description = "Draws a level meter beside everyone in your voice channel",
      default = true
   )]
   show:          bool,
   #[setting(
      key = "floorDb",
      title = "Bottom of the scale (dB)",
      description = "-60 matches SonoBus. Raise it to make quiet talkers move the meter more. -90 to -10",
      default = -60.0
   )]
   floor:         f64,
   #[setting(
      key = "frameRate",
      title = "Frame rate",
      description = "How often the meters move. Higher looks smoother and costs a little more",
      default = Rate::Fps15
   )]
   rate:          Rate,
   #[setting(
      key = "showUserAreaButton",
      title = "Button by mute and deafen",
      description = "Adds a button next to mute and deafen that turns the meters on and off",
      default = true
   )]
   button:        bool,
   #[setting(
      key = "showPeak",
      title = "Peak line",
      description = "Shows a thin line at the loudest recent level on each meter",
      default = true
   )]
   peak:          bool,
   #[setting(
      key = "peakHoldEnabled",
      title = "Hold the peak",
      description = "Keeps the peak line still for a moment and a half before it falls",
      default = true
   )]
   hold:          bool,
   #[setting(
      key = "showPeakNumbers",
      title = "Peak numbers",
      description = "Shows the loudest level in dB beside each meter",
      default = true
   )]
   numbers:       bool,
   #[setting(
      key = "peakNumberUsers",
      title = "Whose meters show a number",
      description = "Pick everyone, only you or only other people",
      default = Users::All
   )]
   number_users:  Users,
   #[setting(
      key = "peakNumberSurfaces",
      title = "Which sound shows a number",
      description = "Pick voice, screen share sound or both",
      default = Surfaces::Both
   )]
   number_sounds: Surfaces,
   #[setting(
      key = "showSelf",
      title = "Your own microphone",
      description = "Shows a meter for your microphone, beside your name and in a panel above your account",
      default = true
   )]
   me:            bool,
   #[setting(
      key = "selfPanel",
      title = "Microphone panel",
      description = "Shows your microphone level and peak in a panel above your account while in voice",
      default = true
   )]
   panel:         bool,
   #[setting(
      key = "channelMeter",
      title = "Meter on your channel",
      description = "Shows the loudest person's level at the end of your voice channel's row",
      default = true
   )]
   channel:       bool,
   #[setting(
      key = "showWhileDeafened",
      title = "Show while deafened",
      description = "Keeps the meters moving while you are deafened",
      default = true
   )]
   deafened:      bool,
   #[setting(
      key = "showMutedStreamAudio",
      title = "Screen share sound",
      description = "Shows a second meter for the sound of someone's screen share",
      default = true
   )]
   streams:       bool,
}

impl Options {
   const fn who(&self) -> Who {
      match self.number_users {
         Users::All => Who::All,
         Users::Me => Who::Me,
         Users::Others => Who::Others,
      }
   }

   const fn sounds(&self) -> Surface {
      match self.number_sounds {
         Surfaces::Voice => Surface::Voice,
         Surfaces::Streams => Surface::Streams,
         Surfaces::Both => Surface::Both,
      }
   }
}

/// A meter's key: the person and whether it is their screen share's sound.
type Key = (u64, bool);

#[derive(Default)]
struct State {
   watch:      Option<LevelWatch>,
   names:      Option<Decorator>,
   end:        Option<Decorator>,
   button:     Option<(Node, Mounted)>,
   panel:      Option<UserPanel>,
   meters:     HashMap<Key, Meter>,
   mine:       HashMap<Key, bool>,
   drawn:      HashMap<Key, (u8, u8, i16)>,
   channel:    Option<u64>,
   loudest:    (u8, u8, i16),
   panel_seen: (u8, u8, i16),
   deafened:   bool,
   checked_at: u64,
   hidden:     bool,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn meter_glyph(meter: &Meter, peak: bool) -> Glyph {
   Glyph {
      art:   GlyphArt::Svg(logic::svg(meter.level, peak.then_some(meter.peak), WIDTH)),
      color: Some(logic::color(meter.level.max(if peak { meter.peak } else { 0.0 }))),
      uri:   None,
   }
}

fn button_node(on: bool) -> Component {
   Component::Button(Button {
      label:    if on { "Hide VU meters" } else { "Show VU meters" }.to_owned(),
      icon:     Some(Icon::Svg(METER_ICON.to_owned())),
      style:    ButtonStyle::Icon,
      active:   on,
      disabled: false,
   })
}

/// Puts the button by mute and deafen up or down to match the settings.
fn sync_button(options: &Options) {
   STATE.with_borrow_mut(|state| {
      if !options.button {
         state.button = None;
         return;
      }
      if let Some((node, _)) = &state.button {
         let _ = node.update(&button_node(options.show));
         return;
      }
      let Ok(node) = Node::create(TOGGLE, &button_node(options.show)) else {
         return;
      };
      if let Ok(mounted) = mount(Slot::AccountActions.name(), &node) {
         state.button = Some((node, mounted));
      }
   });
}

/// Starts or stops listening to levels to match the settings, and wipes what was drawn.
fn sync_watch(options: &Options) {
   let watch = if options.show {
      match voice::watch_levels(LEVELS, logic::fps(options.rate.fps()), options.streams) {
         Ok(watch) => Some(watch),
         Err(err) => {
            toast(&format!("VU meters can't start: {}", err.name()));
            None
         },
      }
   } else {
      None
   };
   STATE.with_borrow_mut(|state| {
      state.watch = watch;
      clear(state);
   });
}

fn clear(state: &mut State) {
   let keys: Vec<Key> = state.meters.keys().copied().collect();
   state.meters.clear();
   state.mine.clear();
   state.drawn.clear();
   if let Some(names) = &state.names {
      for (user, _) in keys {
         names.invalidate(Some(user));
      }
   }
   if let (Some(end), Some(channel)) = (&state.end, state.channel) {
      end.invalidate(Some(channel));
   }
   state.loudest = (0, 0, 0);
   if let Some(panel) = &state.panel {
      panel.update(None);
   }
}

fn panel_of(meter: &Meter) -> Panel {
   Panel {
      image:    None,
      title:    "Your microphone".to_owned(),
      subtitle: format!("Peak {}", logic::db_text(meter.peak_db)),
      progress: Some(PanelProgress {
         value: meter.level,
         start: String::new(),
         end:   String::new(),
      }),
      buttons:  vec![
         PanelButton {
            tag:    RESET,
            label:  "Reset peaks".to_owned(),
            icon:   None,
            active: false,
         },
         PanelButton {
            tag:    HIDE,
            label:  "Hide until next call".to_owned(),
            icon:   None,
            active: false,
         },
      ],
   }
}

/// Asks the voice engine where the account sits and whether it is deafened, at most once a second.
async fn check_state(at: u64) {
   let due = STATE.with_borrow(|state| at.saturating_sub(state.checked_at) >= STATE_EVERY_MS);
   if !due {
      return;
   }
   let Ok(found) = voice::state().await else {
      return;
   };
   STATE.with_borrow_mut(|state| {
      state.checked_at = at;
      state.deafened = found.self_deaf;
      if state.channel != found.channel {
         if let (Some(end), Some(old)) = (&state.end, state.channel) {
            end.invalidate(Some(old));
         }
         state.channel = found.channel;
      }
   });
}

fn take(levels: &[Level], options: &Options) {
   let floor = logic::floor(options.floor);
   let at = now();
   STATE.with_borrow_mut(|state| {
      if levels.is_empty() || (state.deafened && !options.deafened) {
         clear(state);
         if levels.is_empty() {
            state.hidden = false;
            state.channel = None;
         }
         return;
      }
      let mut live = Vec::with_capacity(levels.len());
      for level in levels {
         if level.mine && !options.me {
            continue;
         }
         if level.from_stream && !options.streams {
            continue;
         }
         let key = (level.user, level.from_stream);
         live.push(key);
         state.mine.insert(key, level.mine);
         state.meters.entry(key).or_default().step(level.db, floor, at, options.hold);
      }
      let gone: Vec<Key> = state.meters.keys().filter(|key| !live.contains(key)).copied().collect();
      for key in &gone {
         state.meters.remove(key);
         state.mine.remove(key);
         state.drawn.remove(key);
      }
      let mut changed: Vec<u64> = gone.iter().map(|(user, _)| *user).collect();
      for (key, meter) in &state.meters {
         let look = meter.bucket(options.numbers);
         if state.drawn.insert(*key, look) != Some(look) {
            changed.push(key.0);
         }
      }
      changed.sort_unstable();
      changed.dedup();
      if let Some(names) = &state.names {
         for user in changed {
            names.invalidate(Some(user));
         }
      }
      let loudest = state
         .meters
         .values()
         .max_by(|a, b| a.level.total_cmp(&b.level))
         .map_or((0, 0, 0), |meter| meter.bucket(false));
      if loudest != state.loudest {
         state.loudest = loudest;
         if let (Some(end), Some(channel)) = (&state.end, state.channel) {
            end.invalidate(Some(channel));
         }
      }
      draw_panel(state, options);
   });
}

fn draw_panel(state: &mut State, options: &Options) {
   let me = state
      .mine
      .iter()
      .find(|((_, stream), mine)| **mine && !stream)
      .and_then(|(key, _)| state.meters.get(key))
      .copied();
   let want = options.panel && options.me && !state.hidden;
   match (want, me) {
      (true, Some(meter)) => {
         let look = meter.bucket(true);
         if state.panel.is_some() && look == state.panel_seen {
            return;
         }
         state.panel_seen = look;
         if let Some(panel) = &state.panel {
            panel.update(Some(&panel_of(&meter)));
         } else if let Ok(panel) = add_user_panel(Some(&panel_of(&meter))) {
            state.panel = Some(panel);
         }
      },
      _ => {
         if state.panel.take().is_some() {
            state.panel_seen = (0, 0, 0);
         }
      },
   }
}

fn reset_peaks() {
   STATE.with_borrow_mut(|state| {
      for meter in state.meters.values_mut() {
         meter.reset_peak();
      }
      state.drawn.clear();
      state.panel_seen = (u8::MAX, 0, 0);
      if let Some(names) = &state.names {
         names.invalidate(None);
      }
   });
}

struct VoiceVuMeters;

#[sunbird_sdk::plugin(
   name: "Voice VU Meters",
   platform: "desktop",
   settings: Options,
   grants: [voice],
   description: "Shows a live level meter beside everyone in your voice channel",
   version: "0.1.0",
   author: "Kurtzon",
)]
impl Plugin for VoiceVuMeters {
   async fn init() -> Result<(), String> {
      let names = decorate(NAMES, Decoration::MemberName.name(), 0)
         .map_err(|err| format!("member-name: {}", err.name()))?;
      let end = decorate(CHANNEL, Decoration::ChannelEnd.name(), 0)
         .map_err(|err| format!("channel-end: {}", err.name()))?;
      STATE.with_borrow_mut(|state| {
         state.names = Some(names);
         state.end = Some(end);
      });
      let options = Options::load();
      sync_button(&options);
      sync_watch(&options);
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      sync_button(&options);
      sync_watch(&options);
   }

   async fn voice_levels(_tag: u32, levels: Vec<Level>) {
      if !levels.is_empty() {
         check_state(now()).await;
      }
      take(&levels, &Options::load());
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if !matches!(event, Event::Press) {
         return;
      }
      match tag {
         TOGGLE => {
            let on = !Options::load().show;
            settings::set("showMeters", &settings::Value::Switch(on));
            let options = Options::load();
            sync_button(&options);
            sync_watch(&options);
            toast(if on { "VU meters on" } else { "VU meters off" });
         },
         RESET => reset_peaks(),
         HIDE => STATE.with_borrow_mut(|state| {
            state.hidden = true;
            state.panel = None;
         }),
         _ => {},
      }
   }

   fn render(tag: u32, id: u64) -> Option<Rendered> {
      let options = Options::load();
      STATE.with_borrow(|state| {
         match tag {
            NAMES => {
               let mut icons = Vec::new();
               let mut text = String::new();
               for stream in [false, true] {
                  let Some(meter) = state.meters.get(&(id, stream)) else {
                     continue;
                  };
                  icons.push(meter_glyph(meter, options.peak));
                  let mine = state.mine.get(&(id, stream)).copied().unwrap_or(false);
                  if options.numbers
                     && logic::shows_number(options.who(), options.sounds(), mine, stream)
                  {
                     if !text.is_empty() {
                        text.push(' ');
                     }
                     text.push_str(&logic::db_text(meter.peak_db));
                  }
               }
               (!icons.is_empty()).then(|| {
                  Rendered {
                     pieces: vec![Piece {
                        text,
                        color: None,
                        icons,
                     }],
                     tint:   None,
                  }
               })
            },
            CHANNEL if options.channel && state.channel == Some(id) => {
               let meter = state.meters.values().max_by(|a, b| a.level.total_cmp(&b.level))?;
               Some(Rendered {
                  pieces: vec![Piece {
                     text:  String::new(),
                     color: None,
                     icons: vec![meter_glyph(meter, false)],
                  }],
                  tint:   None,
               })
            },
            _ => None,
         }
      })
   }
}
