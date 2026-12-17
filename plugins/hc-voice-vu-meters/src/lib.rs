mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use logic::Pair;
use sunbird::plugin::{
   host::now,
   ui::{
      Decorator,
      Glyph,
      GlyphArt,
      Piece,
      Rendered,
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
/// How often the plugin asks which voice channel the account is in.
const STATE_EVERY_MS: u64 = 1000;
/// The original drew every animation frame; Sunbird draws 30 a second at most.
const FPS: u32 = 30;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "floorDb",
      title = "Meter floor",
      description = "Bottom of the meter scale in dB, from -80 to -20. -60 matches SonoBus; raise it to make quiet talkers move the meter more",
      default = -60.0
   )]
   floor:   f64,
   #[setting(
      key = "showPeak",
      title = "Peak hold",
      description = "Show the peak hold line on each bar. It holds for 1.5 seconds, then falls at 12 dB a second",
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
   meters:     HashMap<u64, Pair>,
   drawn:      HashMap<u64, [u8; 4]>,
   channel:    Option<u64>,
   loudest:    [u8; 4],
   checked_at: u64,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn meter_glyph(pair: &Pair, peak: bool) -> Glyph {
   Glyph {
      art:   GlyphArt::Svg(logic::svg(pair.look(), peak)),
      color: Some(logic::color(pair.level())),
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
         state.channel = None;
         return;
      }
      let mut live = Vec::with_capacity(levels.len());
      for level in levels {
         if level.from_stream || (level.mine && !options.me) {
            continue;
         }
         live.push(level.user);
         // Other people's levels refresh only about once a second, but the speaking flag is live, so
         // a bar falls as soon as its person stops.
         let quiet = !level.mine && !level.speaking;
         let (left, right) = if quiet { (-100.0, None) } else { (level.db, level.right_db) };
         state.meters.entry(level.user).or_default().step(left, right, floor, at);
      }
      let gone: Vec<u64> = state.meters.keys().filter(|user| !live.contains(user)).copied().collect();
      for user in &gone {
         state.meters.remove(user);
         state.drawn.remove(user);
      }
      let mut changed = gone;
      for (user, pair) in &state.meters {
         let look = pair.look();
         if state.drawn.insert(*user, look) != Some(look) {
            changed.push(*user);
         }
      }
      if let Some(names) = &state.names {
         for user in changed {
            names.invalidate(Some(user));
         }
      }
      let loudest = state.meters.values().max_by(|a, b| a.level().total_cmp(&b.level())).map_or([0; 4], Pair::look);
      if loudest != state.loudest {
         state.loudest = loudest;
         if let (Some(end), Some(channel)) = (&state.end, state.channel) {
            end.invalidate(Some(channel));
         }
      }
   });
}

struct VoiceVuMeters;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [voice],
   description: "Draws left and right voice meters with a divider next to everyone in your voice channel",
   version: "0.3.1",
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
