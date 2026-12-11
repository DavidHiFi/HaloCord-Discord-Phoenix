mod logic;

use std::cell::Cell;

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
   ui::toast,
};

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
}

thread_local! {
   static RUN: Cell<u64> = const { Cell::new(0) };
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
   defer(0, run);
}

struct AnimatedStatus;

#[sunbird_sdk::plugin(
   name: "Animated Status",
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   enabled: false,
   warning: "Changes your custom status every few seconds, which everyone can see",
   description: "Cycles your custom status through a list you write",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for AnimatedStatus {
   async fn init() -> Result<(), String> {
      restart();
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      restart();
   }

   async fn deferred(_tag: u32, run: u64) {
      // A short pause so typing in the list doesn't send a status per key.
      sleep(2_000).await;
      let mut index = 0;
      let mut failures = 0;
      while RUN.get() == run {
         let options = Options::load();
         let list = logic::parse(&options.statuses);
         let Some(status) = list.get(index.min(list.len().saturating_sub(1))) else {
            return;
         };
         if put(status).await {
            failures = 0;
         } else {
            failures += 1;
            if failures == 3 {
               toast("Animated Status could not change your status");
               return;
            }
         }
         index = logic::next(index, list.len(), options.shuffle, now());
         sleep(wait_ms(options.seconds)).await;
      }
   }
}
