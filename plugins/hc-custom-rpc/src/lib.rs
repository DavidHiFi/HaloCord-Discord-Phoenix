mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use logic::Look;
use sunbird::plugin::{
   discord_write::{
      Activity,
      show_activity,
   },
   host::{
      defer,
      now,
      sleep,
   },
   log::{
      Level,
      write,
   },
   ui::toast,
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Kind {
   #[choice(value = "playing", label = "Playing")]
   Playing,
   #[choice(value = "listening", label = "Listening to")]
   Listening,
   #[choice(value = "watching", label = "Watching")]
   Watching,
   #[choice(value = "competing", label = "Competing in")]
   Competing,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Timer {
   #[choice(value = "none", label = "No timer")]
   None,
   #[choice(value = "since", label = "Time since it was turned on")]
   Since,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "enablePresence", title = "Show Custom RPC", description = "Whether to show the presence", default = true)]
   enabled:     bool,
   #[setting(
      key = "appID",
      title = "App ID",
      description = "The ID of a Discord app you made at discord.com/developers. Its name is the activity's name",
      default = ""
   )]
   app:         String,
   #[setting(key = "type", title = "Kind", description = "The word before the app's name", default = Kind::Playing)]
   kind:        Kind,
   #[setting(key = "details", title = "First line", description = "The line under the name", default = "")]
   details:     String,
   #[setting(key = "state", title = "Second line", description = "The line under that", default = "")]
   state:       String,
   #[setting(key = "imageBig", title = "Big picture", description = "A picture link, or the name of an image uploaded to your app", default = "")]
   large_image: String,
   #[setting(key = "imageBigTooltip", title = "Big picture tip", description = "Text shown when someone points at the big picture", default = "")]
   large_text:  String,
   #[setting(key = "imageSmall", title = "Small picture", description = "A picture link, or the name of an image uploaded to your app", default = "")]
   small_image: String,
   #[setting(key = "imageSmallTooltip", title = "Small picture tip", description = "Text shown when someone points at the small picture", default = "")]
   small_text:  String,
   #[setting(key = "buttonOneText", title = "First button", description = "The first button's label. Empty for none", default = "")]
   one_label:   String,
   #[setting(key = "buttonOneURL", title = "First button link", description = "Where the first button goes, starting with https://", default = "")]
   one_url:     String,
   #[setting(key = "buttonTwoText", title = "Second button", description = "The second button's label. Empty for none", default = "")]
   two_label:   String,
   #[setting(key = "buttonTwoURL", title = "Second button link", description = "Where the second button goes, starting with https://", default = "")]
   two_url:     String,
   #[setting(key = "timestampMode", title = "Timer", description = "Show how long the activity has been up", default = Timer::None)]
   timer:       Timer,
   #[setting(key = "partySize", title = "Party size", description = "How many are in the party, with Party max. 0 for none", default = 0.0)]
   party_size:  f64,
   #[setting(key = "partyMaxSize", title = "Party max", description = "The most the party can hold, with Party size. 0 for none", default = 0.0)]
   party_max:   f64,
}

#[derive(Default)]
struct State {
   shown:   Option<Activity>,
   sent:    Option<(u64, String)>,
   started: Option<u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   static RUN: Cell<u64> = const { Cell::new(0) };
}

fn party(options: &Options) -> Option<(u32, u32)> {
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
   let size = options.party_size.clamp(0.0, f64::from(u32::MAX)) as u32;
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
   let most = options.party_max.clamp(0.0, f64::from(u32::MAX)) as u32;
   (size > 0 && most > 0).then_some((size, most))
}

fn look(options: &Options, started: u64) -> Look {
   Look {
      kind:        match options.kind {
         Kind::Playing => 0,
         Kind::Listening => 2,
         Kind::Watching => 3,
         Kind::Competing => 5,
      },
      details:     options.details.clone(),
      state:       options.state.clone(),
      large_image: options.large_image.clone(),
      large_text:  options.large_text.clone(),
      small_image: options.small_image.clone(),
      small_text:  options.small_text.clone(),
      buttons:     vec![(options.one_label.clone(), options.one_url.clone()), (options.two_label.clone(), options.two_url.clone())],
      party:       party(options),
      start:       (options.timer == Timer::Since).then_some(started),
   }
}

/// Ok when the activity is up, or there is nothing to show. The error when
/// Discord's local activity socket refused, which at a fresh start usually
/// means Phoenix has not opened it yet and a retry is worth it.
async fn show(options: &Options, force: bool) -> Result<(), String> {
   let Some(client) = logic::app_id(&options.app).filter(|_| options.enabled) else {
      STATE.with_borrow_mut(|state| {
         state.shown = None;
         state.sent = None;
      });
      return Ok(());
   };
   let started = STATE.with_borrow(|state| state.started).unwrap_or_else(now);
   let json = logic::activity(&look(options, started));
   if !force && STATE.with_borrow(|state| state.sent.as_ref().is_some_and(|(id, sent)| *id == client && *sent == json)) {
      return Ok(());
   }
   match show_activity(client, json.clone()).await {
      Ok(activity) => {
         STATE.with_borrow_mut(|state| {
            // The old handle goes only after the new activity is up, so it never flickers off.
            state.shown = Some(activity);
            state.sent = Some((client, json));
            if state.started.is_none() {
               state.started = Some(started);
            }
         });
         Ok(())
      },
      Err(err) => {
         // The handle to a closed socket is no use; letting go of it lets the
         // next try open a fresh one.
         STATE.with_borrow_mut(|state| {
            state.shown = None;
            state.sent = None;
         });
         Err(err)
      },
   }
}

fn restart() {
   let run = RUN.get() + 1;
   RUN.set(run);
   defer(0, run);
}

struct CustomRpc;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   enabled: false,
   warning: "Shows the activity you write on your profile for everyone who can see your activity",
   description: "Shows an activity you write yourself on your profile",
   version: "0.1.4",
   author: "DavidHiFi",
)]
impl Plugin for CustomRpc {
   async fn init() -> Result<(), String> {
      restart();
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      restart();
   }

   async fn deferred(_tag: u32, run: u64) {
      // Other apps on the PC push their own activity and take the headline
      // slot, so keep showing ours every 30 seconds.
      // A failure backs off to one try a minute and never gives up, so the
      // activity comes back by itself after Discord closes its socket. Each
      // new reason is logged once, and one toast says why.
      let mut shown = false;
      let mut tries = 0;
      let mut logged: Option<String> = None;
      while RUN.get() == run {
         match show(&Options::load(), shown).await {
            Ok(()) => {
               if tries > 0 {
                  write(Level::Info, &format!("hc-custom-rpc: shown again after {tries} failed tries"));
               }
               shown = true;
               tries = 0;
               logged = None;
               sleep(30_000).await;
            },
            Err(err) => {
               tries += 1;
               if logged.as_deref() != Some(err.as_str()) {
                  write(Level::Info, &format!("hc-custom-rpc: {err}"));
                  logged = Some(err.clone());
               }
               if tries == logic::TOAST_AFTER {
                  toast(logic::trouble(&err));
               }
               sleep(logic::retry_wait(tries)).await;
            },
         }
      }
   }
}
