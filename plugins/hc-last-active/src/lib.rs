mod logic;

use std::cell::RefCell;

use logic::Scope;
use sunbird::plugin::{
   discord::get,
   host::sleep,
   json::Value,
   log::{
      Level,
      write,
   },
   ui::{
      Action,
      Choice,
      MenuAction,
      MenuTarget,
      add_menu_action,
      current_place,
      navigate,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "onPeople", title = "On people", description = "Add User's Last Message on a person's right-click menu", default = true)]
   on_people:   bool,
   #[setting(key = "onChannels", title = "On channels", description = "Add Your Last Message on a channel's right-click menu", default = true)]
   on_channels: bool,
}

const PERSON: u32 = 1;
const CHANNEL: u32 = 2;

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

fn row(tag: u32, target: MenuTarget, label: &str, children: Vec<Choice>) -> Option<Action> {
   add_menu_action(tag, target, &MenuAction {
      row: choice(label),
      priority: 0,
      conditional: false,
      children,
   })
   .inspect_err(|err| write(Level::Info, &format!("hc-last-active: no menu row: {}", err.name())))
   .ok()
}

fn sync(options: &Options) {
   ROWS.set(Vec::new());
   let mut rows = Vec::new();
   if options.on_people {
      rows.extend(row(PERSON, MenuTarget::User, "User's Last Message", vec![choice("In this channel"), choice("In this server")]));
   }
   if options.on_channels {
      rows.extend(row(CHANNEL, MenuTarget::Channel, "Your Last Message", Vec::new()));
   }
   ROWS.set(rows);
}

fn snowflake(value: &Value) -> Option<u64> {
   value.unsigned().or_else(|| value.text()?.parse().ok())
}

fn id(value: &Value, key: &str) -> Option<u64> {
   value.get(key).as_ref().and_then(snowflake)
}

fn wait_ms(body: &str) -> u32 {
   Value::parse(body)
      .and_then(|value| value.get("retry_after")?.number())
      .filter(|secs| secs.is_finite() && *secs >= 0.0)
      .map_or(1000, |secs| {
         #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped first")]
         let ms = (secs * 1000.0).clamp(500.0, 10_000.0) as u32;
         ms
      })
}

async fn fetch(path: &str) -> Result<Value, String> {
   for attempt in 0..4 {
      let response = get(path.to_owned()).await.map_err(|err| format!("{err:?}"))?;
      match response.status {
         // 202 means Discord is still indexing the server for search.
         202 | 429 if attempt < 3 => sleep(wait_ms(&response.body)).await,
         200..300 => return Value::parse(&response.body).ok_or_else(|| "Discord's answer is not JSON".to_owned()),
         403 => return Err("you can't search here".to_owned()),
         status => return Err(format!("Discord said {status}")),
      }
   }
   Err("Discord is still getting search ready, try again soon".to_owned())
}

async fn guild_of(channel: u64) -> Result<Option<u64>, String> {
   Ok(id(&fetch(&format!("/channels/{channel}")).await?, "guild_id"))
}

async fn me() -> Result<u64, String> {
   id(&fetch("/users/@me").await?, "id").ok_or_else(|| "Discord did not say who you are".to_owned())
}

async fn jump(scope: Scope, author: u64) -> Result<(), String> {
   let found = fetch(&logic::search_path(scope, author)).await?;
   let hits: Vec<(u64, u64)> = found
      .get("messages")
      .map(|groups| {
         groups
            .items()
            .iter()
            .filter_map(|group| {
               let hit = group.items().into_iter().next()?;
               Some((id(&hit, "channel_id")?, id(&hit, "id")?))
            })
            .collect()
      })
      .unwrap_or_default();
   let Some((channel, message)) = logic::newest(&hits) else {
      return Err("couldn't find any recent messages from this user".to_owned());
   };
   let guild = match scope {
      Scope::Channel { guild, .. } => guild,
      Scope::Server(guild) => Some(guild),
   };
   navigate(guild, channel, Some(message)).map_err(|err| format!("could not jump there ({})", err.name()))
}

async fn act(tag: u32, child: Option<u32>, id: u64) -> Result<(), String> {
   if tag == CHANNEL {
      let guild = guild_of(id).await?;
      return jump(Scope::Channel { guild, channel: id }, me().await?).await;
   }
   let place = current_place();
   match child {
      Some(1) => {
         let guild = place.guild.ok_or("open a server first")?;
         jump(Scope::Server(guild), id).await
      },
      _ => {
         let channel = place.channel.ok_or("open a channel first")?;
         jump(Scope::Channel { guild: place.guild, channel }, id).await
      },
   }
}

struct LastActive;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_read],
   description: "Jumps to the last message someone, or you, sent in a channel or server",
   version: "0.1.1",
   author: "DavidHiFi",
)]
impl Plugin for LastActive {
   async fn init() -> Result<(), String> {
      sync(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      sync(&options);
   }

   async fn menu_action(tag: u32, child: Option<u32>, _target: MenuTarget, id: u64) {
      if let Err(problem) = act(tag, child, id).await {
         toast(&format!("Last Active: {problem}."));
      }
   }
}
