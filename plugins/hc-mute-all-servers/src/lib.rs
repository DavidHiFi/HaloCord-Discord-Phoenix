mod logic;

use std::cell::{
   Cell as Flag,
   RefCell,
};

use logic::{
   Level as Loudness,
   Mute,
};
use sunbird::plugin::{
   discord_write::{
      Write,
      WriteMethod,
      command,
      send,
   },
   host::sleep,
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
      Action,
      Choice,
      MenuAction,
      MenuTarget,
      add_menu_action,
      choose,
      toast,
   },
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Notify {
   #[choice(value = "nothing", label = "Nothing")]
   Nothing,
   #[choice(value = "mentions", label = "Only mentions")]
   Mentions,
   #[choice(value = "all", label = "All messages")]
   All,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "askFirst",
      title = "Ask before muting",
      description = "Show a yes or no box before muting every server",
      default = true
   )]
   ask_first:          bool,
   #[setting(
      key = "markRead",
      title = "Mark everything read",
      description = "Clear the unread marks on every server as well",
      default = true
   )]
   mark_read:          bool,
   #[setting(
      key = "includeDms",
      title = "Mark direct messages read",
      description = "Clear unread direct messages too, where Discord says which message was last",
      default = true
   )]
   include_dms:        bool,
   #[setting(
      key = "suppressEveryone",
      title = "Hide @everyone and @here",
      description = "Stop @everyone and @here pinging you on every server",
      default = true
   )]
   suppress_everyone:  bool,
   #[setting(
      key = "suppressRoles",
      title = "Hide role mentions",
      description = "Stop role mentions pinging you on every server",
      default = true
   )]
   suppress_roles:     bool,
   #[setting(
      key = "notifications",
      title = "Still notify me for",
      description = "What a muted server may still notify you about",
      default = Notify::Nothing
   )]
   notifications:      Notify,
   #[setting(
      key = "mobilePush",
      title = "Phone notifications",
      description = "Keep phone push notifications on for muted servers",
      default = false
   )]
   mobile_push:        bool,
   #[setting(
      key = "delayMs",
      title = "Pause between servers (ms)",
      description = "Time between each server's change, so Discord doesn't slow you down. \
                     Never less than 250",
      default = 500.0
   )]
   delay_ms:           f64,
   #[setting(
      key = "skipGuildIds",
      title = "Servers to leave alone",
      description = "Server ids to skip, split by commas",
      default = ""
   )]
   skip_guild_ids:     String,
   #[setting(
      key = "showToasts",
      title = "Show progress notes",
      description = "Say when it starts and how many servers it changed",
      default = true
   )]
   show_toasts:        bool,
}

thread_local! {
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
   static BUSY: Flag<bool> = const { Flag::new(false) };
}

const MIN_DELAY_MS: u32 = 250;
const TRIES: u32 = 3;

fn say(text: &str) {
   if Options::load().show_toasts {
      toast(text);
   }
}

fn id_of(value: &Value) -> Option<u64> {
   value.unsigned().or_else(|| value.text().as_deref().and_then(logic::snowflake))
}

/// Every server the account is in: the client's own list, else its cache.
async fn guild_ids() -> Vec<u64> {
   if let Ok(raw) = command("list_guilds".to_owned(), "{}".to_owned()).await
      && let Some(list) = Value::parse(&raw)
   {
      let ids: Vec<u64> = list
         .items()
         .iter()
         .filter_map(|guild| {
            guild.get("id").or_else(|| guild.get("guild_id")).as_ref().and_then(id_of)
         })
         .collect();
      if !ids.is_empty() {
         return ids;
      }
   }
   match sql("SELECT k FROM guilds".to_owned(), Vec::new()).await {
      Ok(rows) => rows
         .rows
         .into_iter()
         .filter_map(|row| match row.into_iter().next() {
            Some(Cell::Text(key)) => logic::snowflake(&key),
            Some(Cell::Integer(key)) => u64::try_from(key).ok(),
            _ => None,
         })
         .collect(),
      Err(err) => {
         write(Level::Warn, &format!("mute-all-servers: cache read failed: {err}"));
         Vec::new()
      },
   }
}

/// Sends one change, waiting and trying again when Discord asks it to slow down.
async fn send_paced(method: WriteMethod, path: String, body: String) -> bool {
   for _ in 0..TRIES {
      let request = Write {
         method,
         path: path.clone(),
         body: Some(body.clone()),
      };
      match send(request).await {
         Ok(response) if (200..300).contains(&response.status) => return true,
         Ok(response) if response.status == 429 => {
            let after = Value::parse(&response.body)
               .and_then(|body| body.get("retry_after"))
               .and_then(|value| value.number());
            sleep(logic::backoff_ms(after, 1000)).await;
         },
         Ok(response) => {
            write(Level::Warn, &format!("mute-all-servers: {path} answered {}", response.status));
            return false;
         },
         Err(err) => {
            write(Level::Warn, &format!("mute-all-servers: {path} failed: {}", err.name()));
            return false;
         },
      }
   }
   false
}

/// Marks unread direct messages read. Returns true when some had to be left unread.
async fn read_dms() -> bool {
   let Ok(raw) = command("list_unread_channels".to_owned(), "{}".to_owned()).await else {
      return true;
   };
   let Some(list) = Value::parse(&raw) else {
      return true;
   };
   let mut known = Vec::new();
   let mut unknown = 0_usize;
   for entry in list.items() {
      if entry.get("guild_id").and_then(|id| id.text()).is_some_and(|id| !id.is_empty()) {
         continue;
      }
      let channel = entry.get("channel_id").or_else(|| entry.get("id")).as_ref().and_then(id_of);
      let message = entry.get("last_message_id").as_ref().and_then(id_of);
      match (channel, message) {
         (Some(channel), Some(message)) => known.push((channel, message)),
         _ => unknown += 1,
      }
   }
   // Discord takes at most 100 per bulk read.
   for chunk in known.chunks(100) {
      if !send_paced(WriteMethod::Post, "/read-states/ack-bulk".to_owned(), logic::ack_bulk_body(chunk))
         .await
      {
         unknown += chunk.len();
      }
   }
   unknown > 0
}

async fn confirm() -> bool {
   if !Options::load().ask_first {
      return true;
   }
   let options = vec![
      Choice {
         label:  "Mute everything".to_owned(),
         icon:   None,
         danger: true,
      },
      Choice {
         label:  "Cancel".to_owned(),
         icon:   None,
         danger: false,
      },
   ];
   choose(
      Some("Mute all servers?".to_owned()),
      Some(
         "Every server you are in gets muted with no end date. Undoing it means changing each \
          server back by hand."
            .to_owned(),
      ),
      options,
   )
   .await
      == Some(0)
}

async fn run() {
   let options = Options::load();
   say("Muting all servers and clearing notifications...");
   let skip = logic::id_list(&options.skip_guild_ids);
   let guilds = logic::targets(&guild_ids().await, &skip);
   let mut dms_skipped = false;
   if options.mark_read && !guilds.is_empty() {
      // The client's own read path, the same one Read All uses.
      if let Err(err) = command("ack_guilds".to_owned(), logic::ack_body(&guilds)).await {
         write(Level::Warn, &format!("mute-all-servers: marking read failed: {err}"));
      }
   }
   if options.mark_read && options.include_dms {
      dms_skipped = read_dms().await;
   }
   let mute = Mute {
      suppress_everyone: options.suppress_everyone,
      suppress_roles:    options.suppress_roles,
      level:             match options.notifications {
         Notify::Nothing => Loudness::Nothing,
         Notify::Mentions => Loudness::Mentions,
         Notify::All => Loudness::All,
      },
      mobile_push:       options.mobile_push,
   };
   let body = logic::settings_body(mute);
   let delay = logic::whole(options.delay_ms, MIN_DELAY_MS, 60_000);
   let (mut muted, mut failed) = (0, 0);
   for (index, guild) in guilds.iter().enumerate() {
      if index > 0 {
         sleep(delay).await;
      }
      let path = format!("/users/@me/guilds/{guild}/settings");
      if send_paced(WriteMethod::Patch, path, body.clone()).await {
         muted += 1;
      } else {
         failed += 1;
      }
   }
   say(&logic::summary(muted, failed, options.mark_read, dms_skipped));
}

struct MuteAllServers;

#[sunbird_sdk::plugin(
   name: "Mute All Servers",
   platform: "desktop",
   settings: Options,
   grants: [gateway, discord_write],
   enabled: false,
   warning: "Changes the notification settings of every server you are in when you use it",
   description: "Adds Mute All Servers & Mark As Read to a server's menu: mutes every server with no end date and clears their unread marks",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for MuteAllServers {
   async fn init() -> Result<(), String> {
      let row = MenuAction {
         row:         Choice {
            label:  "Mute all servers & mark as read".to_owned(),
            icon:   None,
            danger: true,
         },
         priority:    0,
         conditional: false,
         children:    Vec::new(),
      };
      let action = add_menu_action(0, MenuTarget::Guild, &row)
         .map_err(|err| format!("menu row: {}", err.name()))?;
      ROW.set(Some(action));
      Ok(())
   }

   async fn menu_action(_tag: u32, _child: Option<u32>, _target: MenuTarget, _id: u64) {
      if BUSY.get() {
         say("Already muting servers");
         return;
      }
      if !confirm().await {
         return;
      }
      BUSY.set(true);
      run().await;
      BUSY.set(false);
   }
}
