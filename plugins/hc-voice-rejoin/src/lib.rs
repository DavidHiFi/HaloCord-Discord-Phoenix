mod logic;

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
   ui::toast,
   voice,
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum CallEnded {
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
   #[setting(
      key = "rejoinDelay",
      title = "Rejoin delay",
      description = "Seconds to wait before rejoining the voice channel, 1 to 10",
      default = 2.0
   )]
   delay:    f64,
   #[setting(
      key = "rejoinTimeout",
      title = "Rejoin timeout",
      description = "Don't attempt to rejoin after this many seconds have passed since disconnecting, 5 to 120",
      default = 30.0
   )]
   within:   f64,
   #[setting(
      key = "preventReconnectIfCallEnded",
      title = "Prevent reconnect if the call ended",
      description = "Do not reconnect if the call has ended or the voice channel is empty or does not exist",
      default = CallEnded::Both
   )]
   ended:    CallEnded,
   #[setting(key = "applyOnlyToDms", title = "Apply only to DMs", description = "Only apply to DMs", default = false)]
   dms_only: bool,
}

const KEY: &str = "last";
const START: u32 = 0;
const HEARTBEAT: u32 = 1;
const VOICE: u32 = 2;
const LEFT: u32 = 3;
/// How long after leaving the saved channel is forgotten. Discord may report a leave as it closes,
/// and that one must still be rejoined.
const LEFT_MS: u32 = 2_000;
/// How often the saved channel's time is refreshed while in voice, so the timeout counts from when
/// Discord closed. Nothing runs while out of voice.
const HEARTBEAT_MS: u32 = 4_000;

thread_local! {
   static HOOK: RefCell<Option<Subscription>> = const { RefCell::new(None) };
   /// Which heartbeat is the live one. Raised to stop it.
   static BEAT: Cell<u64> = const { Cell::new(0) };
   /// The channel the account sits in now: its server (0 for a call) and itself.
   static SEAT: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
}

fn save(guild: u64, channel: u64) {
   if storage::set(KEY, &logic::encode(Last { guild, channel, at: now() })).is_err() {
      write(Level::Info, "hc-voice-rejoin: could not save the channel");
   }
}

/// Notes where the account sits now. Leaving forgets the channel.
fn seat(place: Option<(u64, u64)>) {
   let before = SEAT.replace(place);
   match place {
      Some((guild, channel)) => {
         save(guild, channel);
         if before.is_none() {
            let beat = BEAT.get() + 1;
            BEAT.set(beat);
            defer(HEARTBEAT, beat);
         }
      },
      None => {
         let beat = BEAT.get() + 1;
         BEAT.set(beat);
         defer(LEFT, beat);
      },
   }
}

/// Where the account is in voice, if it is.
async fn current() -> Option<(u64, u64)> {
   let state = voice::state().await.ok().filter(|state| state.connected)?;
   Some((state.guild.unwrap_or(0), state.channel?))
}

async fn rejoin() {
   if let Some(place) = current().await {
      seat(Some(place));
      return;
   }
   let Some(last) = storage::get(KEY).as_deref().and_then(logic::decode) else {
      return;
   };
   let options = Options::load();
   // Judged on the time Discord came back, not after the wait.
   let opened = now();
   sleep(logic::seconds(options.delay, 1.0, 10.0)).await;
   if SEAT.get().is_some() {
      return;
   }
   let rules = Rules {
      within_ms: u64::from(logic::seconds(options.within, 5.0, 120.0)),
      dms_only:  options.dms_only,
      prevent:   match options.ended {
         CallEnded::None => Prevent::Never,
         CallEnded::Dms => Prevent::Dms,
         CallEnded::Servers => Prevent::Servers,
         CallEnded::Both => Prevent::Both,
      },
   };
   if !logic::in_time(last, opened, rules) {
      storage::delete(KEY);
      return;
   }
   if logic::needs_others(last, rules) {
      // Who is in voice can land a moment after Discord connects.
      let me = current_user();
      let mut others = false;
      for _ in 0..20 {
         if let Ok(people) = voice::participants(Some(last.channel)).await {
            others = people.iter().any(|person| Some(person.user) != me);
         }
         if others {
            break;
         }
         sleep(250).await;
      }
      if !others {
         storage::delete(KEY);
         return;
      }
   }
   for _ in 0..3 {
      if SEAT.get().is_some() || current().await.is_some() {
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

struct VoiceRejoin;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [voice, gateway],
   description: "Rejoins DM/Server call automatically when restarting Discord.",
   version: "0.2.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for VoiceRejoin {
   async fn init() -> Result<(), String> {
      let hook = subscribe(VOICE, "VOICE_STATE_UPDATE", Filter { channel: None, guild: None, author: None })
         .map_err(|err| err.name().to_owned())?;
      HOOK.set(Some(hook));
      defer(START, 0);
      Ok(())
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      let json = payload.json();
      let Some(me) = current_user() else { return };
      if json.get("user_id").and_then(|user| user.unsigned()) != Some(me) {
         return;
      }
      let id = |key: &str| json.get(key).and_then(|value| value.unsigned());
      seat(id("channel_id").map(|channel| (id("guild_id").unwrap_or(0), channel)));
   }

   async fn deferred(tag: u32, beat: u64) {
      if tag == START {
         rejoin().await;
         return;
      }
      if tag == LEFT {
         sleep(LEFT_MS).await;
         if BEAT.get() == beat {
            storage::delete(KEY);
         }
         return;
      }
      loop {
         sleep(HEARTBEAT_MS).await;
         if BEAT.get() != beat {
            return;
         }
         let Some((guild, channel)) = SEAT.get() else { return };
         save(guild, channel);
      }
   }
}
