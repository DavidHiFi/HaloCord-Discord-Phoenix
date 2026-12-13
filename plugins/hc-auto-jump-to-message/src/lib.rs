//! Auto Jump to Message: opens the chat a desktop notification came from.
//!
//! Discord's RPC notifications name a channel. This plugin jumps to it,
//! unless that channel is muted for you or, while the unfocused-only setting
//! is on, you are already looking at it. Sunbird cannot yet tell whether its
//! window has focus, so that setting uses the open chat as its stand-in
//! until a focus query lands in the fork.

mod logic;

use std::cell::RefCell;

use sunbird::plugin::{
   discord::get,
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   stores::{
      Cell,
      sql,
   },
   ui::{
      current_place,
      navigate,
   },
};

const NOTIFICATION: &str = "RPC_NOTIFICATION_CREATE";

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "onlyWhenUnfocused",
      title = "Only when Discord is not focused",
      description = "Sunbird cannot tell if its window is focused yet, so while this is on it jumps unless that chat is already open. Turn it off to always jump",
      default = true
   )]
   only_unfocused: bool,
}

thread_local! {
   static HOOK: RefCell<Option<Subscription>> = const { RefCell::new(None) };
}

fn id(json: &Value, key: &str) -> Option<u64> {
   let value = json.get(key)?;
   value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
}

/// The server a channel belongs to, from the client's own store. None for DMs.
async fn guild_of(channel: u64) -> Option<u64> {
   let text = sql(
      "SELECT CAST(v AS TEXT) FROM channels WHERE k = ? LIMIT 1".to_owned(),
      vec![format!("{channel:020}")],
   )
   .await
   .ok()?
   .rows
   .into_iter()
   .next()?
   .into_iter()
   .next();
   let text = match text {
      Some(Cell::Text(text)) => text,
      Some(Cell::Blob(bytes)) => String::from_utf8(bytes).ok()?,
      _ => return None,
   };
   let json = Value::parse(&text)?;
   id(&json, "guild_id")
}

/// Whether you muted this channel in its server. Unknown reads as not muted,
/// so a failed check never swallows a jump.
async fn muted(guild: u64, channel: u64) -> bool {
   let Ok(response) = get(format!("/users/@me/guilds/{guild}/settings/channels/{channel}")).await else {
      return false;
   };
   if response.status != 200 {
      return false;
   }
   Value::parse(&response.body)
      .and_then(|json| json.get("muted"))
      .and_then(|muted| muted.boolean())
      .unwrap_or(false)
}

struct AutoJumpToMessage;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, discord_read],
   description: "Automatically opens the channel from a desktop notification",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for AutoJumpToMessage {
   async fn init() -> Result<(), String> {
      match subscribe(
         0,
         NOTIFICATION,
         Filter {
            channel: None,
            guild:   None,
            author:  None,
         },
      ) {
         Ok(hook) => HOOK.set(Some(hook)),
         Err(err) => {
            // A build without this event in its registry loses only the jump.
            write(Level::Warn, &format!("Auto Jump to Message: no notification event in this build ({})", err.name()));
         },
      }
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _settings: Options) {}

   async fn gateway_event(_tag: u32, payload: &Payload) {
      let channel = payload
         .channel()
         .or_else(|| id(&payload.json(), "channel_id"))
         .or_else(|| payload.json().get("channel").and_then(|chan| id(&chan, "id")));
      let Some(channel) = channel else {
         return;
      };
      let options = Options::load();
      let open = current_place().channel;
      if !logic::should_jump(options.only_unfocused, open, channel, false) {
         return;
      }
      let guild = guild_of(channel).await;
      let is_muted = match guild {
         Some(guild) => muted(guild, channel).await,
         None => false,
      };
      if !logic::should_jump(options.only_unfocused, open, channel, is_muted) {
         return;
      }
      if let Err(err) = navigate(guild, channel, None) {
         write(Level::Warn, &format!("Auto Jump to Message: could not jump ({})", err.name()));
      }
   }
}
