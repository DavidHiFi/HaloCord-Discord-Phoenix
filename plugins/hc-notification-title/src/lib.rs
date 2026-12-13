mod logic;

use std::cell::RefCell;

use logic::{
   Message,
   Place,
   Recent,
};
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      now,
      sleep,
   },
   json::Value,
   messages::{
      NotificationHook,
      hook_notifications,
   },
   stores::{
      Cell,
      sql,
   },
};

/// How often a notification looks for its message, which can arrive just
/// after it, and the pause between looks. Discord's text shows after 150 ms.
const LOOKS: u32 = 5;
const PAUSE_MS: u32 = 15;

const DM: u64 = 1;

#[derive(Default)]
struct State {
   messages: Option<Subscription>,
   titles:   Option<NotificationHook>,
   recent:   Recent,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn text(json: &Value, key: &str) -> Option<String> {
   json
      .get(key)
      .and_then(|value| value.text())
      .filter(|text| !text.is_empty())
}

fn id(json: &Value, key: &str) -> Option<u64> {
   let value = json.get(key)?;
   value
      .text()
      .and_then(|text| text.parse().ok())
      .or_else(|| value.unsigned())
}

/// The names of who wrote the message `json`, the one shown there first.
fn names(json: &Value) -> Vec<String> {
   let author = json.get("author");
   let author = author.as_ref();
   [
      json.get("member").and_then(|member| text(&member, "nick")),
      author.and_then(|author| text(author, "global_name")),
      author.and_then(|author| text(author, "username")),
   ]
   .into_iter()
   .flatten()
   .collect()
}

fn read(json: &Value) -> Option<Message> {
   let author = json.get("author").and_then(|author| id(&author, "id"));
   let me = current_user();
   if author == me {
      return None;
   }
   let replied = json.get("referenced_message").and_then(|replied| {
      let author = replied
         .get("author")
         .and_then(|author| id(&author, "id"))?;
      if Some(author) == me {
         Some("you".to_owned())
      } else {
         names(&replied).into_iter().next()
      }
   });
   Some(Message {
      id: id(json, "id")?,
      channel: id(json, "channel_id")?,
      guild: id(json, "guild_id"),
      names: names(json),
      replied,
      content: text(json, "content").unwrap_or_default(),
      at: now(),
   })
}

async fn cached(query: &str, key: String) -> Option<Value> {
   let rows = sql(query.to_owned(), vec![key]).await.ok()?;
   match rows.rows.first()?.first()? {
      Cell::Text(text) => Value::parse(text),
      _ => None,
   }
}

/// Discord stores a channel under its server and itself, a DM under server 0.
async fn channel(guild: Option<u64>, id: u64) -> Option<Value> {
   let key = format!("{:020}:{id:020}", guild.unwrap_or(0));
   cached("SELECT CAST(v AS TEXT) FROM channels WHERE k = ? LIMIT 1", key).await
}

/// Where `message` was sent. `None` in a DM, or when Discord has not stored
/// the channel.
async fn place(message: &Message) -> Option<Place> {
   let json = channel(message.guild, message.channel).await?;
   let kind = json.get("type").and_then(|kind| kind.unsigned());
   if kind == Some(DM) {
      return None;
   }
   let parent = match kind {
      Some(10..=12) => {
         match id(&json, "parent_id") {
            Some(parent) => {
               let parent = channel(message.guild, parent).await;
               parent.and_then(|parent| text(&parent, "name"))
            },
            None => None,
         }
      },
      _ => None,
   };
   let server = match message.guild {
      Some(guild) => {
         let query = "SELECT CAST(v AS TEXT) FROM guilds WHERE k = ? LIMIT 1";
         let json = cached(query, format!("{guild:020}")).await;
         json.and_then(|json| {
            text(&json, "name").or_else(|| text(&json.get("properties")?, "name"))
         })
      },
      None => None,
   };
   Some(Place {
      channel: text(&json, "name").unwrap_or_default(),
      parent,
      server,
   })
}

struct NotificationTitle;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [gateway, messages],
   description: "Desktop notifications say who wrote, who they replied to, and the channel and server",
   version: "0.1.0",
   author: "HaloCord (from Equicord's NotificationTitle)",
   enabled: false,
)]
impl Plugin for NotificationTitle {
   async fn init() -> Result<(), String> {
      let all = Filter { channel: None, guild: None, author: None };
      let messages =
         subscribe(0, "MESSAGE_CREATE", all).map_err(|err| err.name().to_owned())?;
      STATE.with_borrow_mut(|state| {
         state.messages = Some(messages);
         state.titles = Some(hook_notifications(0));
      });
      Ok(())
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      if let Some(message) = read(&payload.json()) {
         STATE.with_borrow_mut(|state| state.recent.push(message));
      }
   }

   async fn notification(
      _tag: u32,
      title: String,
      body: String,
      ids: Vec<u64>,
   ) -> Option<(String, String)> {
      for look in 0..LOOKS {
         if look > 0 {
            sleep(PAUSE_MS).await;
         }
         let found = STATE
            .with_borrow(|state| state.recent.find(&title, &body, &ids, now()).cloned());
         if let Some(message) = found {
            let place = place(&message).await;
            if place.is_none() && message.guild.is_some() {
               return None;
            }
            return Some((logic::title(&title, &message, place.as_ref())?, body));
         }
      }
      None
   }
}
