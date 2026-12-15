mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use exports::sunbird::plugin::ui_handler::Event;
use logic::Pair;
use sunbird::plugin::{
   host::now,
   types::Place,
   ui::{
      Decorator,
      Glyph,
      GlyphArt,
      Panel,
      PanelButton,
      PanelProgress,
      Piece,
      Rendered,
      UserPanel,
      add_user_panel,
      decorate,
      toast,
   },
   voice::{
      self,
      Level,
      LevelWatch,
   },
};
use sunbird_sdk::Decoration;

const LEVELS: u32 = 1;
const NAMES: u32 = 2;
const CHANNEL: u32 = 3;
const RESET: u32 = 5;
const HIDE: u32 = 6;
/// How often the plugin asks which voice channel the account is in.
const STATE_EVERY_MS: u64 = 1000;
/// The meter beside a name, three times as wide as tall.
const WIDTH: u32 = 30;
/// The original drew every animation frame; Sunbird draws 30 a second at most.
const FPS: u32 = 30;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "floorDb",
      title = "Meter floor",
      description = "Lowest level shown on the meter, in dB. Lower values make quiet voices more visible. -80 to -20",
      default = -60.0
   )]
   floor:   f64,
   #[setting(
      key = "showPeak",
      title = "Show peak markers",
      description = "Draws a marker at the highest recent level on each side. It holds for 1.5 seconds, then falls at 12 dB a second",
      default = true
   )]
   peak:    bool,
   #[setting(
      key = "showSelf",
      title = "Show your own meter",
      description = "Shows your own mic level next to your name",
      default = true
   )]
   me:      bool,
   #[setting(
      key = "selfPanel",
      title = "Mic panel",
      description = "Shows your mic level and peak in a panel above your account while in voice. Sunbird only: it stands in for the call tile meter until Sunbird can draw on call tiles",
      default = true
   )]
   panel:   bool,
   #[setting(
      key = "channelMeter",
      title = "Meter on your channel",
      description = "Shows the loudest person's level at the end of your voice channel's row. Sunbird only: it stands in for the meters beside each name in the channel list until Sunbird can draw there",
      default = true
   )]
   channel: bool,
}

#[derive(Default)]
struct State {
   watch:      Option<LevelWatch>,
   names:      Option<Decorator>,
   end:        Option<Decorator>,
   panel:      Option<UserPanel>,
   meters:     HashMap<u64, Pair>,
   me:         Option<u64>,
   drawn:      HashMap<u64, [u8; 4]>,
   channel:    Option<u64>,
   loudest:    [u8; 4],
   panel_seen: [u8; 4],
   checked_at: u64,
   hidden:     bool,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn meter_glyph(pair: &Pair, peak: bool) -> Glyph {
   let top = if peak { pair.left.peak.max(pair.right.peak) } else { 0.0 };
   Glyph {
      art:   GlyphArt::Svg(logic::svg(pair, peak, WIDTH)),
      color: Some(logic::color(pair.level().max(top))),
      uri:   None,
   }
}

fn start_watch() {
   let watch = match voice::watch_levels(LEVELS, FPS, false) {
      Ok(watch) => Some(watch),
      Err(err) => {
         toast(&format!("VU meters can't start: {}", err.name()));
         None
      },
   };
   STATE.with_borrow_mut(|state| {
      state.watch = watch;
      clear(state);
   });
}

fn clear(state: &mut State) {
   let users: Vec<u64> = state.meters.keys().copied().collect();
   state.meters.clear();
   state.me = None;
   state.drawn.clear();
   if let Some(names) = &state.names {
      for user in users {
         names.invalidate(Some(user));
      }
   }
   if let (Some(end), Some(channel)) = (&state.end, state.channel) {
      end.invalidate(Some(channel));
   }
   state.loudest = [0; 4];
   if let Some(panel) = &state.panel {
      panel.update(None);
   }
}

fn panel_of(pair: &Pair) -> Panel {
   Panel {
      image:    None,
      title:    "Your mic".to_owned(),
      subtitle: format!("Peak {}", logic::db_text(pair.peak_db())),
      progress: Some(PanelProgress {
         value: pair.level(),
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

/// Asks the voice engine which channel the account sits in, at most once a second.
async fn check_channel(at: u64) {
   let due = STATE.with_borrow(|state| at.saturating_sub(state.checked_at) >= STATE_EVERY_MS);
   if !due {
      return;
   }
   let Ok(found) = voice::state().await else {
      return;
   };
   STATE.with_borrow_mut(|state| {
      state.checked_at = at;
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
      if levels.is_empty() {
         clear(state);
         state.hidden = false;
         state.channel = None;
         return;
      }
      let mut live = Vec::with_capacity(levels.len());
      for level in levels {
         if level.from_stream || (level.mine && !options.me) {
            continue;
         }
         live.push(level.user);
         if level.mine {
            state.me = Some(level.user);
         }
         state.meters.entry(level.user).or_default().step(level.db, level.right_db, floor, at);
      }
      let gone: Vec<u64> = state.meters.keys().filter(|user| !live.contains(user)).copied().collect();
      for user in &gone {
         state.meters.remove(user);
         state.drawn.remove(user);
         if state.me == Some(*user) {
            state.me = None;
         }
      }
      let mut changed = gone;
      for (user, pair) in &state.meters {
         let look = pair.bucket();
         if state.drawn.insert(*user, look) != Some(look) {
            changed.push(*user);
         }
      }
      if let Some(names) = &state.names {
         for user in changed {
            names.invalidate(Some(user));
         }
      }
      let loudest = state.meters.values().max_by(|a, b| a.level().total_cmp(&b.level())).map_or([0; 4], Pair::bucket);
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
   let me = state.me.and_then(|user| state.meters.get(&user)).copied();
   let want = options.panel && options.me && !state.hidden;
   match (want, me) {
      (true, Some(pair)) => {
         let look = pair.bucket();
         if state.panel.is_some() && look == state.panel_seen {
            return;
         }
         state.panel_seen = look;
         if let Some(panel) = &state.panel {
            panel.update(Some(&panel_of(&pair)));
         } else if let Ok(panel) = add_user_panel(Some(&panel_of(&pair))) {
            state.panel = Some(panel);
         }
      },
      _ => {
         if state.panel.take().is_some() {
            state.panel_seen = [0; 4];
         }
      },
   }
}

fn reset_peaks() {
   STATE.with_borrow_mut(|state| {
      for pair in state.meters.values_mut() {
         pair.reset_peak();
      }
      state.drawn.clear();
      state.panel_seen = [u8::MAX; 4];
      if let Some(names) = &state.names {
         names.invalidate(None);
      }
   });
}

struct VoiceVuMeters;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [voice],
   description: "Draws left and right voice meters with a divider next to everyone in your voice channel",
   version: "0.2.0",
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
      start_watch();
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      STATE.with_borrow_mut(clear);
   }

   async fn voice_levels(_tag: u32, levels: Vec<Level>) {
      if !levels.is_empty() {
         check_channel(now()).await;
      }
      take(&levels, &Options::load());
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if !matches!(event, Event::Press) {
         return;
      }
      match tag {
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
         let pair = match tag {
            NAMES => state.meters.get(&id)?,
            CHANNEL if options.channel && state.channel == Some(id) => {
               state.meters.values().max_by(|a, b| a.level().total_cmp(&b.level()))?
            },
            _ => return None,
         };
         Some(Rendered {
            pieces: vec![Piece {
               text:  String::new(),
               color: None,
               icons: vec![meter_glyph(pair, options.peak)],
            }],
            tint:   None,
         })
      })
   }
}
