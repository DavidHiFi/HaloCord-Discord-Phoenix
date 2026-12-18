mod logic;

use std::cell::RefCell;

use logic::End;
use sunbird::plugin::{
   discord::get,
   entities::Message,
   host::sleep,
   json::Value,
   log::{
      Level,
      write,
   },
   ui::{
      Action,
      Choice,
      MenuTarget,
      MessageAction,
      add_menu_action,
      add_message_action,
      navigate,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "onChannels", title = "On channels", description = "Add Jump To on a channel's right-click menu", default = true)]
   on_channels: bool,
   #[setting(key = "onPeople", title = "On people", description = "Add Jump To on a person's right-click menu, for your DM with them", default = true)]
   on_people:   bool,
   #[setting(key = "onMessages", title = "On messages", description = "Add Jump To on a message's menu, for that person's first or last message in this channel", default = true)]
   on_messages: bool,
}

const ROW: u32 = 1;

thread_local! {
   static ROWS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
}

fn choice(label: &str) -> Choice {
   Choice {
      label:  label.to_owned(),
      icon:   None,
      danger: false,
   }
}

fn shape() -> MessageAction {
   MessageAction {
      row:         choice("Jump To"),
      priority:    0,
      conditional: false,
      children:    vec![choice("First Message"), choice("Last Message")],
   }
}

fn sync(options: &Options) {
   ROWS.set(Vec::new());
   let mut rows = Vec::new();
   let menu = |target: MenuTarget| {
      add_menu_action(ROW, target, &shape())
         .inspect_err(|err| write(Level::Info, &format!("hc-jump-to: no menu row: {}", err.name())))
         .ok()
   };
   if options.on_channels {
      rows.extend(menu(MenuTarget::Channel));
   }
   if options.on_people {
      rows.extend(menu(MenuTarget::User));
   }
   if options.on_messages {
      rows.extend(
         add_message_action(ROW, &shape())
            .inspect_err(|err| write(Level::Info, &format!("hc-jump-to: no message row: {}", err.name())))
            .ok(),
      );
   }
   ROWS.set(rows);
}

fn snowflake(value: &Value) -> Option<u64> {
   value.unsigned().or_else(|| value.text()?.parse().ok())
}

async fn fetch(path: &str) -> Result<Value, String> {
   for attempt in 0..3 {
      let response = get(path.to_owned()).await.map_err(|err| format!("{err:?}"))?;
      match response.status {
         200..300 => return Value::parse(&response.body).ok_or_else(|| "Discord's answer is not JSON".to_owned()),
         // 202 means Discord is still indexing the server for search.
         202 | 429 if attempt < 2 => sleep(logic::retry_after_ms(&response.body)).await,
         403 => return Err("you can't read this chat".to_owned()),
         404 => return Err("Discord can't find this chat".to_owned()),
         status => return Err(format!("Discord said {status}")),
      }
   }
   Err("Discord kept saying slow down".to_owned())
}

/// The server a channel is in, none for DMs.
async fn guild_of(channel: u64) -> Result<Option<u64>, String> {
   Ok(fetch(&format!("/channels/{channel}")).await?.get("guild_id").as_ref().and_then(snowflake))
}

/// Your DM channel with `person`, if Discord lists one.
async fn dm_with(person: u64) -> Result<Option<u64>, String> {
   let channels = fetch("/users/@me/channels").await?.items();
   Ok(channels
      .iter()
      .filter(|channel| channel.get("type").and_then(|kind| kind.integer()) == Some(1))
      .find(|channel| {
         channel
            .get("recipients")
            .is_some_and(|people| people.items().iter().any(|user| user.get("id").as_ref().and_then(snowflake) == Some(person)))
      })
      .and_then(|channel| channel.get("id").as_ref().and_then(snowflake)))
}

async fn jump(guild: Option<u64>, channel: u64, end: End) -> Result<(), String> {
   let page = fetch(&logic::end_path(channel, end)).await?;
   let ids: Vec<u64> = page.items().iter().filter_map(|each| each.get("id").as_ref().and_then(snowflake)).collect();
   let Some(message) = logic::pick(&ids, end) else {
      return Err("there are no messages here yet".to_owned());
   };
   navigate(guild, channel, Some(message)).map_err(|err| format!("could not jump there ({})", err.name()))
}

/// The original's message menu: `author`'s first or last message in this channel, found by search.
async fn jump_author(guild: u64, channel: u64, author: u64, end: End) -> Result<(), String> {
   let found = fetch(&logic::author_path(guild, channel, author, end)).await?;
   let message = found
      .get("messages")
      .and_then(|groups| groups.items().into_iter().next())
      .and_then(|group| group.items().into_iter().next())
      .and_then(|hit| hit.get("id").as_ref().and_then(snowflake));
   let Some(message) = message else {
      return Err("no messages found from this user in this channel".to_owned());
   };
   navigate(Some(guild), channel, Some(message)).map_err(|err| format!("could not jump there ({})", err.name()))
}

fn report(result: Result<(), String>) {
   if let Err(problem) = result {
      toast(&format!("Jump To: {problem}."));
   }
}

struct JumpTo;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_read],
   description: "Adds Jump To rows on channels and people for the first or last message there, and on messages for that person's first or last message in the channel",
   version: "0.1.1",
   author: "DavidHiFi",
)]
impl Plugin for JumpTo {
   async fn init() -> Result<(), String> {
      sync(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      sync(&options);
   }

   async fn menu_action(_tag: u32, child: Option<u32>, target: MenuTarget, id: u64) {
      let Some(end) = child.and_then(End::from_row) else {
         return;
      };
      let result = match target {
         MenuTarget::Channel => match guild_of(id).await {
            Ok(guild) => jump(guild, id, end).await,
            Err(err) => Err(err),
         },
         MenuTarget::User => match dm_with(id).await {
            Ok(Some(channel)) => jump(None, channel, end).await,
            Ok(None) => Err("you have no DM open with this person".to_owned()),
            Err(err) => Err(err),
         },
         MenuTarget::Guild => return,
      };
      report(result);
   }

   async fn message_action(_tag: u32, child: Option<u32>, message: &Message) {
      let Some(end) = child.and_then(End::from_row) else {
         return;
      };
      let Some(channel) = message.channel() else {
         return;
      };
      let author = message.author().and_then(|user| user.id());
      let result = match (message.guild(), author) {
         (Some(guild), Some(author)) => jump_author(guild, channel, author, end).await,
         // DMs have no server search, so these rows keep showing the chat's ends.
         _ => jump(message.guild(), channel, end).await,
      };
      report(result);
   }
}
