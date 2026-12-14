mod logic;

use std::cell::RefCell;

use logic::{
   Later,
   Rules,
};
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
      MessageAction,
      add_message_action,
      navigate,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "includePings", title = "Count pings", description = "Messages that mention the author count as replies too", default = false)]
   include_pings:  bool,
   #[setting(key = "includeAuthor", title = "Count replies to the author", description = "Messages that reply to any message by this author count too", default = false)]
   include_author: bool,
   #[setting(key = "pages", title = "How far to look", description = "Pages of 100 later messages to search before giving up", default = 10.0)]
   pages:          f64,
}

const ROW: u32 = 1;

thread_local! {
   static ROWS: RefCell<Option<Action>> = const { RefCell::new(None) };
}

fn snowflake(value: &Value) -> Option<u64> {
   value.unsigned().or_else(|| value.text()?.parse().ok())
}

fn id(value: &Value, key: &str) -> Option<u64> {
   value.get(key).as_ref().and_then(snowflake)
}

fn later(message: &Value) -> Option<Later> {
   Some(Later {
      id:       id(message, "id")?,
      author:   message.get("author").as_ref().and_then(|author| id(author, "id")).unwrap_or(0),
      replies:  message.get("message_reference").as_ref().and_then(|reference| id(reference, "message_id")),
      mentions: message
         .get("mentions")
         .map(|people| people.items().iter().filter_map(|person| id(person, "id")).collect())
         .unwrap_or_default(),
   })
}

fn retry_after_ms(body: &str) -> u32 {
   Value::parse(body)
      .and_then(|value| value.get("retry_after")?.number())
      .filter(|secs| secs.is_finite() && *secs >= 0.0)
      .map_or(1000, |secs| {
         #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped first")]
         let ms = (secs * 1000.0).clamp(0.0, 60_000.0) as u32;
         ms
      })
}

async fn page(path: &str) -> Result<Vec<Later>, String> {
   for attempt in 0..3 {
      let response = get(path.to_owned()).await.map_err(|err| format!("{err:?}"))?;
      match response.status {
         200..300 => {
            let items = Value::parse(&response.body).map(|value| value.items()).unwrap_or_default();
            return Ok(items.iter().filter_map(later).collect());
         },
         429 if attempt < 2 => sleep(retry_after_ms(&response.body)).await,
         403 => return Err("you can't read this channel's history".to_owned()),
         status => return Err(format!("Discord said {status}")),
      }
   }
   Err("Discord kept saying slow down".to_owned())
}

async fn find(channel: u64, target: u64, author: u64) -> Result<Option<u64>, String> {
   let options = Options::load();
   let rules = Rules {
      pings:  options.include_pings,
      author: options.include_author,
   };
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped first")]
   let pages = options.pages.clamp(1.0, 100.0) as u32;
   let mut known: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
   known.insert(target, author);
   let mut after = target;
   for _ in 0..pages {
      let seen = page(&logic::page_path(channel, after)).await?;
      for each in &seen {
         known.insert(each.id, each.author);
      }
      if let Some(reply) = logic::first_reply(&seen, target, author, rules, &known) {
         return Ok(Some(reply));
      }
      match logic::next_after(&seen) {
         Some(next) if seen.len() >= 100 => after = next,
         _ => return Ok(None),
      }
   }
   Ok(None)
}

struct FindReply;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_read],
   description: "Adds a Find reply row on messages that jumps to the first reply to it",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for FindReply {
   async fn init() -> Result<(), String> {
      let row = add_message_action(ROW, &MessageAction {
         row:         Choice {
            label:  "Find reply".to_owned(),
            icon:   None,
            danger: false,
         },
         priority:    0,
         conditional: false,
         children:    Vec::new(),
      })
      .inspect_err(|err| write(Level::Info, &format!("hc-find-reply: no message row: {}", err.name())))
      .ok();
      ROWS.set(row);
      Ok(())
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let (Some(channel), Some(target)) = (message.channel(), message.id()) else {
         return;
      };
      let author = message.author().and_then(|author| author.id()).unwrap_or(0);
      match find(channel, target, author).await {
         Ok(Some(reply)) => {
            if let Err(err) = navigate(message.guild(), channel, Some(reply)) {
               toast(&format!("Find Reply: could not jump there ({}).", err.name()));
            }
         },
         Ok(None) => toast("Find Reply: no reply found."),
         Err(err) => toast(&format!("Find Reply: {err}.")),
      }
   }
}
