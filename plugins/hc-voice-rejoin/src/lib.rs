mod logic;

use std::cell::Cell;

use logic::{
   Last,
   Rules,
};
use sunbird::plugin::{
   host::{
      defer,
      now,
      sleep,
   },
   log::{
      Level,
      write,
   },
   storage,
   ui::toast,
   voice,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "rejoinDelay", title = "Wait before rejoining", description = "Seconds to wait after Discord starts before joining again", default = 3.0)]
   delay:    f64,
   #[setting(key = "rejoinTimeout", title = "Rejoin only within", description = "Minutes since you were last seen in voice. 0 means always rejoin", default = 15.0)]
   within:   f64,
   #[setting(key = "applyOnlyToDms", title = "DM calls only", description = "Rejoin DM and group calls, but not server voice channels", default = false)]
   dms_only: bool,
}

const KEY: &str = "last";
/// How often the current channel is written down.
const WATCH_MS: u32 = 10_000;

thread_local! {
   static RUN: Cell<u64> = const { Cell::new(0) };
}

fn clamp_ms(value: f64, unit: f64, most: f64) -> u64 {
   if value.is_finite() && value > 0.0 { (value.min(most) * unit) as u64 } else { 0 }
}

async fn rejoin(options: &Options) {
   let Some(last) = storage::get(KEY).as_deref().and_then(logic::decode) else {
      return;
   };
   let rules = Rules { within_ms: clamp_ms(options.within, 60_000.0, 100_000.0), dms_only: options.dms_only };
   if !logic::should_rejoin(last, now(), rules) {
      return;
   }
   for _ in 0..3 {
      if voice::state().await.is_ok_and(|state| state.connected) {
         return;
      }
      match voice::join((last.guild != 0).then_some(last.guild), last.channel).await {
         Ok(()) => return,
         Err(err) => write(Level::Info, &format!("hc-voice-rejoin: {}", err.name())),
      }
      sleep(3_000).await;
   }
   toast("Voice Rejoin: could not get you back into voice");
}

/// Writes down the channel you sit in, and forgets it when you leave.
fn note(state: Option<&voice::VoiceState>) {
   match state.filter(|state| state.connected).and_then(|state| state.channel.map(|channel| (state.guild, channel))) {
      Some((guild, channel)) => {
         let last = Last { guild: guild.unwrap_or(0), channel, at: now() };
         if storage::set(KEY, &logic::encode(last)).is_err() {
            write(Level::Info, "hc-voice-rejoin: could not save the channel");
         }
      },
      None => storage::delete(KEY),
   }
}

struct VoiceRejoin;

#[sunbird_sdk::plugin(
   name: "Voice Rejoin",
   platform: "desktop",
   settings: Options,
   grants: [voice],
   description: "Puts you back in your voice channel after Discord closes or reloads",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for VoiceRejoin {
   async fn init() -> Result<(), String> {
      let run = RUN.get() + 1;
      RUN.set(run);
      defer(0, run);
      Ok(())
   }

   async fn deferred(_tag: u32, run: u64) {
      let options = Options::load();
      sleep(u32::try_from(clamp_ms(options.delay, 1_000.0, 120.0)).unwrap_or(3_000)).await;
      rejoin(&options).await;
      while RUN.get() == run {
         match voice::state().await {
            Ok(state) => note(Some(&state)),
            Err(voice::VoiceError::NotConnected) => note(None),
            Err(_) => {},
         }
         sleep(WATCH_MS).await;
      }
   }
}
