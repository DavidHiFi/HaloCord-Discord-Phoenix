mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event;
use hcs_logic::json;

use sunbird::plugin::{
   discord_write::{
      Write,
      WriteMethod,
      send,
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
   types::{
      Icon,
      Place,
   },
   ui::{
      Button,
      ButtonStyle,
      Choice,
      Component,
      Mounted,
      Node,
      choose,
      mount,
      open_sunbird_settings,
      toast,
   },
};
use sunbird_sdk::Slot;

const NAME: &str = "hc-animated-status";
const CYCLE: u32 = 0;
const AUTO_START: u32 = 1;
/// Discord is still signing in when plugins start, so the first status waits this long.
const START_DELAY_MS: u32 = 3_000;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "statuses",
      title = "Statuses",
      description = "One status per line. Put an emoji and a | in front for an emoji, like 🎮 | Gaming",
      default = ""
   )]
   statuses: String,
   #[setting(key = "interval", title = "Seconds per status", description = "How long each status stays. At least 10, so Discord doesn't slow you down", default = 30.0)]
   seconds:  f64,
   #[setting(key = "random", title = "Shuffle", description = "Pick the next status at random instead of in order", default = false)]
   shuffle:  bool,
   #[setting(key = "autoStart", title = "Start by itself", description = "Start the cycle when Discord opens. Off means you start it from the button", default = false)]
   auto:     bool,
   #[setting(key = "button", title = "Button in the title bar", description = "A clock at the top right that starts and stops the cycle", default = true)]
   button:   bool,
}

thread_local! {
   /// Bumped on every start and stop, so an older cycle sees it is stale and ends.
   static RUN: Cell<u64> = const { Cell::new(0) };
   static RUNNING: Cell<bool> = const { Cell::new(false) };
   static BUTTON: RefCell<Option<(Node, Mounted)>> = const { RefCell::new(None) };
}

fn look() -> Component {
   let running = RUNNING.get();
   Component::Button(Button {
      label:    logic::label(running).to_owned(),
      icon:     Some(Icon::Mana("Clock".to_owned())),
      style:    ButtonStyle::Icon,
      active:   running,
      disabled: false,
   })
}

/// HaloCord put this button in the title bar. A Sunbird without that row has the channel header.
fn sync_button(shown: bool) {
   BUTTON.set(None);
   if !shown {
      return;
   }
   let made = Node::create(0, &look()).and_then(|node| {
      let mounted = mount("title-bar", &node).or_else(|_| mount(Slot::HeaderActions.name(), &node))?;
      Ok((node, mounted))
   });
   match made {
      Ok(button) => BUTTON.set(Some(button)),
      Err(err) => write(Level::Info, &format!("{NAME}: no button: {}", err.name())),
   }
}

fn mark(running: bool) {
   RUNNING.set(running);
   BUTTON.with_borrow(|button| {
      if let Some((node, _)) = button {
         let _ = node.update(&look());
      }
   });
}

fn wait_ms(seconds: f64) -> u32 {
   if seconds.is_finite() { (seconds.clamp(10.0, 3_600.0) * 1000.0) as u32 } else { 30_000 }
}

async fn put(status: &logic::Status) -> bool {
   let settings = logic::base64(&logic::encode(status, now()));
   let sent = send(Write {
      method: WriteMethod::Patch,
      path:   "/users/@me/settings-proto/1".to_owned(),
      body:   Some(json::object([("settings", json::string(&settings))])),
   })
   .await;
   match sent {
      Ok(response) if (200..300).contains(&response.status) => true,
      Ok(response) => {
         write(Level::Info, &format!("hc-animated-status: Discord answered {}", response.status));
         response.status == 429
      },
      Err(err) => {
         write(Level::Info, &format!("hc-animated-status: {}", err.name()));
         false
      },
   }
}

fn restart() {
   let run = RUN.get() + 1;
   RUN.set(run);
   defer(CYCLE, run);
}

fn start() {
   if logic::parse(&Options::load().statuses).is_empty() {
      toast("Add some statuses first!");
      return;
   }
   mark(true);
   restart();
   toast("Animated status started!");
}

fn stop() {
   RUN.set(RUN.get() + 1);
   mark(false);
   toast("Animated status stopped!");
}

async fn menu() {
   let running = RUNNING.get();
   let options = vec![
      Choice {
         label:  if running { "Stop" } else { "Start" }.to_owned(),
         icon:   Some(Icon::Mana(if running { "Stop" } else { "Play" }.to_owned())),
         danger: running,
      },
      Choice { label: "Settings".to_owned(), icon: Some(Icon::Mana("Settings".to_owned())), danger: false },
   ];
   match choose(Some("Animated Status".to_owned()), None, options).await {
      Some(0) if running => stop(),
      Some(0) => start(),
      Some(_) => {
         if open_sunbird_settings(Some(NAME)).is_err() {
            toast("Animated Status couldn't open its settings");
         }
      },
      None => {},
   }
}

struct AnimatedStatus;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   enabled: false,
   warning: "Changes your custom status every few seconds, which everyone can see",
   description: "Cycles your custom status through a list you write",
   version: "0.1.1",
   author: "DavidHiFi",
)]
impl Plugin for AnimatedStatus {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      sync_button(options.button);
      if options.auto {
         defer(AUTO_START, RUN.get());
      }
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      match key {
         OptionsKey::Button => sync_button(options.button),
         OptionsKey::Auto => {},
         OptionsKey::Statuses | OptionsKey::Seconds | OptionsKey::Shuffle => {
            if RUNNING.get() {
               restart();
            }
         },
      }
   }

   async fn ui_event(_tag: u32, event: Event, _place: Place) {
      if matches!(event, Event::Press) {
         menu().await;
      }
   }

   async fn deferred(tag: u32, run: u64) {
      if tag == AUTO_START {
         sleep(START_DELAY_MS).await;
         if RUN.get() == run {
            start();
         }
         return;
      }
      // A short pause so typing in the list doesn't send a status per key.
      sleep(2_000).await;
      let mut index = 0;
      let mut failures = 0;
      while RUN.get() == run {
         let options = Options::load();
         let list = logic::parse(&options.statuses);
         let Some(status) = list.get(index.min(list.len().saturating_sub(1))) else {
            mark(false);
            return;
         };
         if put(status).await {
            failures = 0;
         } else {
            failures += 1;
            if failures == 3 && RUN.get() == run {
               mark(false);
               toast("Animated Status could not change your status");
               return;
            }
         }
         index = logic::next(index, list.len(), options.shuffle, now());
         sleep(wait_ms(options.seconds)).await;
      }
   }
}
