mod logic;
mod tracker;

use std::cell::{
   Cell,
   RefCell,
};

use logic::{
   Last,
   Prevent,
   Rules,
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
      now,
      sleep,
   },
   log::{
      Level,
      write,
   },
   storage,
   voice,
};
use sunbird_sdk::Event;
use tracker::{
   EVENTS,
   Tracker,
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum PreventChoice {
   #[choice(value = "none", label = "None")]
   None,
   #[choice(value = "dms", label = "DMs only")]
   Dms,
   #[choice(value = "servers", label = "Servers only")]
   Servers,
   #[choice(value = "both", label = "DMs and Servers")]
   Both,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "rejoinDelay", title = "Rejoin delay", description = "Set Delay before rejoining voice channel, in seconds from 1 to 10.", default = 2.0)]
   delay:    f64,
   #[setting(key = "rejoinTimeout", title = "Rejoin timeout", description = "Don't attempt to rejoin after this many seconds have passed since disconnecting (5 to 120).", default = 30.0)]
   timeout:  f64,
   #[setting(key = "preventReconnectIfCallEnded", title = "Prevent reconnect if call ended", description = "Do not reconnect if the call has ended or the voice channel is empty or does not exist.", default = PreventChoice::Both)]
   prevent:  PreventChoice,
   #[setting(key = "applyOnlyToDms", title = "Apply only to DMs", description = "Only apply to DMs.", default = false)]
   dms_only: bool,
}

const KEY: &str = "last";
/// How often the current channel is written down.
const WATCH_MS: u32 = 10_000;

/// Gateway hooks are `READ + index` into `EVENTS`; DM calls arrive on `CALLS`.
const READ: u32 = 100;
const CALLS: u32 = 200;
/// How long to wait for Discord's first gateway snapshot before rejoining without it.
const READY_WAIT_MS: u32 = 5_000;

#[derive(Default)]
struct Watch {
   tracker: Tracker,
   ready:   bool,
   hooks:   Vec<Subscription>,
}

thread_local! {
   static RUN: Cell<u64> = const { Cell::new(0) };
   static WATCH: RefCell<Watch> = RefCell::new(Watch::default());
}

fn clamp_ms(value: f64, unit: f64, most: f64) -> u64 {
   if value.is_finite() && value > 0.0 { (value.min(most) * unit) as u64 } else { 0 }
}

/// People other than you in `last`'s channel (0 when the server channel is gone), or none
/// before the gateway snapshot has come.
fn others_in(last: Last) -> Option<usize> {
   let me = current_user();
   WATCH.with_borrow(|watch| {
      if !watch.ready {
         return None;
      }
      if last.guild != 0 && !watch.tracker.rooms.contains_key(&last.channel) {
         return Some(0);
      }
      Some(watch.tracker.seats.users(last.channel).into_iter().filter(|user| Some(*user) != me).count())
   })
}

async fn rejoin(options: &Options) {
   let Some(last) = storage::get(KEY).as_deref().and_then(logic::decode) else {
      return;
   };
   let prevent = match options.prevent {
      PreventChoice::None => Prevent::None,
      PreventChoice::Dms => Prevent::Dms,
      PreventChoice::Servers => Prevent::Servers,
      PreventChoice::Both => Prevent::Both,
   };
   let rules = Rules { within_ms: clamp_ms(options.timeout.max(5.0), 1_000.0, 120.0), dms_only: options.dms_only, prevent };
   let mut waited = 0;
   while !WATCH.with_borrow(|watch| watch.ready) && waited < READY_WAIT_MS {
      sleep(250).await;
      waited += 250;
   }
   if !logic::should_rejoin(last, now(), rules, others_in(last)) {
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
   platform: "desktop",
   settings: Options,
   grants: [gateway, voice],
   description: "Puts you back in your voice channel after Discord closes or reloads",
   version: "0.2.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for VoiceRejoin {
   async fn init() -> Result<(), String> {
      let filter = || Filter { channel: None, guild: None, author: None };
      let mut hooks = Vec::with_capacity(EVENTS.len() + 1);
      for (index, event) in (0u32..).zip(EVENTS) {
         hooks.push(subscribe(READ + index, event, filter()).map_err(|err| err.name().to_owned())?);
      }
      hooks.push(subscribe(CALLS, Event::CallCreate.name(), filter()).map_err(|err| err.name().to_owned())?);
      WATCH.with_borrow_mut(|watch| watch.hooks = hooks);
      let run = RUN.get() + 1;
      RUN.set(run);
      defer(0, run);
      Ok(())
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let json = payload.json();
      WATCH.with_borrow_mut(|watch| {
         if tag == CALLS {
            for state in json.get("voice_states").map(|list| list.items()).unwrap_or_default() {
               if let Some(user) = tracker::id(&state, "user_id") {
                  watch.tracker.seats.set(0, user, tracker::seat(&state));
               }
            }
         } else if let Some(index) = tag.checked_sub(READ) {
            watch.tracker.read(index as usize, &json);
            watch.ready |= index <= 1;
         }
      });
   }

   async fn deferred(_tag: u32, run: u64) {
      let options = Options::load();
      sleep(u32::try_from(clamp_ms(options.delay.max(1.0), 1_000.0, 10.0)).unwrap_or(2_000)).await;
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
