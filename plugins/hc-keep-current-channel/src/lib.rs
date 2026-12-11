mod logic;

use std::cell::Cell;

use sunbird::plugin::{
   host::{
      current_user,
      defer,
      sleep,
   },
   log::{
      Level,
      write,
   },
   storage,
   ui::{
      current_place,
      navigate,
   },
};

/// How often the open channel is written down.
const WATCH_MS: u32 = 5_000;
/// How long Discord gets to settle before the saved channel opens.
const SETTLE_MS: u32 = 2_500;

thread_local! {
   static RUN: Cell<u64> = const { Cell::new(0) };
}

fn restart() {
   let run = RUN.get() + 1;
   RUN.set(run);
   defer(0, run);
}

fn go_back(user: u64) {
   let Some((guild, channel)) = storage::get(&logic::key(user)).as_deref().and_then(logic::decode) else {
      return;
   };
   if current_place().channel == Some(channel) {
      return;
   }
   if let Err(err) = navigate(guild, channel, None) {
      write(Level::Info, &format!("hc-keep-current-channel: {}", err.name()));
   }
}

fn note(user: u64) {
   let place = current_place();
   if let Some(channel) = place.channel
      && storage::set(&logic::key(user), &logic::encode(place.guild, channel)).is_err()
   {
      write(Level::Info, "hc-keep-current-channel: could not save the channel");
   }
}

struct KeepCurrentChannel;

#[sunbird_sdk::plugin(
   name: "Keep Current Channel",
   platform: "desktop",
   description: "Opens the channel you were in after a restart or an account switch",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for KeepCurrentChannel {
   async fn init() -> Result<(), String> {
      restart();
      Ok(())
   }

   async fn account_switched(_user: u64) {
      restart();
   }

   async fn deferred(_tag: u32, run: u64) {
      sleep(SETTLE_MS).await;
      let Some(user) = current_user() else {
         return;
      };
      if RUN.get() != run {
         return;
      }
      go_back(user);
      sleep(SETTLE_MS).await;
      while RUN.get() == run && current_user() == Some(user) {
         note(user);
         sleep(WATCH_MS).await;
      }
   }
}
