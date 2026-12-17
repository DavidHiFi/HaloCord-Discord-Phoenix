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
   stores::{
      Cell as SqlCell,
      sql,
   },
   types::Place,
   ui::{
      current_place,
      navigate,
   },
};

/// How long Discord gets to settle before the saved channel opens.
const SETTLE_MS: u32 = 2_500;

thread_local! {
   static RUN: Cell<u64> = const { Cell::new(0) };
   /// The account whose saved channel has been dealt with, so its new places may be written.
   static WATCHED: Cell<Option<u64>> = const { Cell::new(None) };
}

fn restart() {
   let run = RUN.get() + 1;
   RUN.set(run);
   WATCHED.set(None);
   defer(0, run);
}

fn log(text: &str) {
   write(Level::Info, &format!("hc-keep-current-channel: {text}"));
}

/// Where Discord keeps `channel`: its server, `None` inside for a DM. Nothing when Discord does
/// not know the channel, or no longer knows its server.
async fn home(channel: u64) -> Option<Option<u64>> {
   let rows = sql(logic::HOME.to_owned(), vec![logic::key_pattern(channel)])
      .await
      .inspect_err(|err| log(&format!("could not look the channel up: {err}")))
      .ok()?;
   match rows.rows.into_iter().next()?.into_iter().next()? {
      SqlCell::Text(key) => logic::home_of_key(&key, channel),
      SqlCell::Blob(key) => logic::home_of_key(str::from_utf8(&key).ok()?, channel),
      _ => None,
   }
}

/// Opens the saved channel, only when Discord still knows it: opening any other shows "You don't
/// have access to this link" over the window.
async fn go_back(user: u64, run: u64) {
   let Some(channel) = storage::get(&logic::key(user)).as_deref().and_then(logic::decode) else {
      return;
   };
   if current_place().channel == Some(channel) {
      return;
   }
   let Some(guild) = home(channel).await else {
      log("the saved channel is gone, staying here");
      return;
   };
   if RUN.get() != run {
      return;
   }
   if let Err(err) = navigate(guild, channel, None) {
      log(err.name());
   }
}

async fn note(user: u64, place: Place) {
   let Some(channel) = place.channel else {
      return;
   };
   let guild = match place.guild {
      Some(guild) => Some(guild),
      None => match home(channel).await {
         Some(guild) => guild,
         None => return,
      },
   };
   if WATCHED.get() == Some(user)
      && storage::set(&logic::key(user), &logic::encode(guild, channel)).is_err()
   {
      log("could not save the channel");
   }
}

struct KeepCurrentChannel;

#[sunbird_sdk::plugin(
   platform: "desktop",
   description: "Opens the channel you were in after a restart or an account switch",
   version: "0.1.1",
   author: "DavidHiFi",
   enabled: false,
   grants: [gateway],
)]
impl Plugin for KeepCurrentChannel {
   async fn init() -> Result<(), String> {
      restart();
      Ok(())
   }

   async fn account_switched(_user: u64) {
      restart();
   }

   async fn place_changed(place: Place) {
      if let Some(user) = current_user().filter(|user| WATCHED.get() == Some(*user)) {
         note(user, place).await;
      }
   }

   async fn deferred(_tag: u32, run: u64) {
      sleep(SETTLE_MS).await;
      // Signing in late is an account switch, which starts this again.
      let Some(user) = current_user() else {
         return;
      };
      if RUN.get() != run {
         return;
      }
      go_back(user, run).await;
      sleep(SETTLE_MS).await;
      if RUN.get() == run && current_user() == Some(user) {
         WATCHED.set(Some(user));
         note(user, current_place()).await;
      }
   }
}
