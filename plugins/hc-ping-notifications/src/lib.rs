mod logic;

use std::{
   cell::RefCell,
   collections::HashSet,
};

use logic::{
   Rules,
   Seen,
};
use sunbird::plugin::{
   gateway::{
      Filter,
      GatewayError,
      Payload,
      Subscription,
      subscribe,
   },
   host::current_user,
   json::Value,
   stores::{
      Cell,
      sql,
   },
   ui::{
      PictureShape,
      current_place,
      notify,
      notify_picture,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "mentions", title = "Mentions", description = "A banner when someone pings you", default = true)]
   mentions:       bool,
   #[setting(key = "dms", title = "Direct messages", description = "A banner for DMs and group DMs", default = true)]
   dms:            bool,
   #[setting(key = "friends", title = "Friends in servers", description = "A banner for every message a friend sends in a server", default = false)]
   friends:        bool,
   #[setting(key = "showInActive", title = "Open channel too", description = "Also show a banner for the channel you are reading", default = false)]
   show_in_active: bool,
   #[setting(key = "ignoreMuted", title = "Skip muted and blocked", description = "No banner from muted servers, muted channels or blocked people", default = true)]
   ignore_muted:   bool,
   #[setting(key = "avatar", title = "Show avatar", description = "Put the sender's avatar on the banner", default = true)]
   avatar:         bool,
   #[setting(key = "sticky", title = "Keep banners up", description = "Leave the banner until it is closed", default = false)]
   sticky:         bool,
   #[setting(key = "length", title = "Preview length", description = "Characters of the message shown", default = 200.0)]
   length:         f64,
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Ready,
   Relationship,
   Unrelationship,
   Message,
}

#[derive(Default)]
struct State {
   hooks:   Vec<Subscription>,
   friends: HashSet<u64>,
   blocked: HashSet<u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn id(json: &Value, key: &str) -> Option<u64> {
   json.get(key).and_then(|value| value.unsigned())
}

fn text(json: &Value, key: &str) -> Option<String> {
   json.get(key).and_then(|value| value.text())
}

fn person(json: &Value) -> Option<u64> {
   id(json, "id").or_else(|| id(json, "user_id"))
}

/// Whether the server is muted, or this channel or its category has a mute override, from the
/// client's cache. Keys are zero-padded to 20 digits; DMs sit under server 0.
const MUTED: &str = "SELECT
   COALESCE((SELECT json_extract(CAST(v AS TEXT), '$.muted') FROM user_guild_settings
      WHERE k = printf('%020d', ?1)), 0)
   + (SELECT COUNT(*) FROM user_guild_settings u, json_each(CAST(u.v AS TEXT), '$.channel_overrides') o
      WHERE u.k = printf('%020d', ?1) AND json_extract(o.value, '$.muted')
      AND json_extract(o.value, '$.channel_id') IN (?2,
         (SELECT json_extract(CAST(c.v AS TEXT), '$.parent_id') FROM channels c
            WHERE c.k = printf('%020d:%020d', ?1, ?2))))";

const CHANNEL_NAME: &str =
   "SELECT json_extract(CAST(v AS TEXT), '$.name') FROM channels WHERE k = printf('%020d:%020d', ?1, ?2)";

async fn first(query: &str, args: Vec<String>) -> Option<Cell> {
   sql(query.to_owned(), args).await.ok()?.rows.into_iter().next()?.into_iter().next()
}

struct PingNotifications;

#[sunbird_sdk::plugin(
   name: "Ping Notifications",
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Shows a desktop banner when you are pinged, get a DM, or a friend talks in a server, skipping muted places",
   version: "0.1.0",
   author: "DavidHiFi",
   tags: Hook,
   enabled: false,
)]
impl Plugin for PingNotifications {
   async fn init() -> Result<(), String> {
      let all = || Filter { channel: None, guild: None, author: None };
      let gateway = |err: GatewayError| err.name().to_owned();
      let mut hooks = Vec::new();
      for (hook, event) in [
         (Hook::Ready, "READY"),
         (Hook::Relationship, "RELATIONSHIP_ADD"),
         (Hook::Unrelationship, "RELATIONSHIP_REMOVE"),
         (Hook::Message, "MESSAGE_CREATE"),
      ] {
         hooks.push(subscribe(hook.into(), event, all()).map_err(gateway)?);
      }
      STATE.with_borrow_mut(|state| state.hooks = hooks);
      Ok(())
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      let json = payload.json();
      match tag {
         Hook::Ready => {
            let list = json.get("relationships").map(|list| list.items()).unwrap_or_default();
            let of = |kind: u64| -> HashSet<u64> {
               list.iter().filter(|rel| id(rel, "type") == Some(kind)).filter_map(person).collect()
            };
            let (friends, blocked) = (of(1), of(2));
            STATE.with_borrow_mut(|state| {
               state.friends = friends;
               state.blocked = blocked;
            });
         },
         Hook::Relationship | Hook::Unrelationship => {
            let Some(user) = person(&json) else { return };
            let kind = id(&json, "type");
            let added = matches!(tag, Hook::Relationship);
            STATE.with_borrow_mut(|state| {
               state.friends.remove(&user);
               state.blocked.remove(&user);
               if added && kind == Some(1) {
                  state.friends.insert(user);
               } else if added && kind == Some(2) {
                  state.blocked.insert(user);
               }
            });
         },
         Hook::Message => message(&json).await,
      }
   }
}

async fn message(json: &Value) {
   let Some(me) = current_user() else { return };
   let Some(author) = json.get("author") else { return };
   let (Some(author_id), Some(channel)) = (id(&author, "id"), id(json, "channel_id")) else {
      return;
   };
   let options = Options::load();
   let guild = id(json, "guild_id");
   let mentions = json.get("mentions").map(|list| list.items()).unwrap_or_default();
   let everyone = json.get("mention_everyone").and_then(|value| value.boolean()).unwrap_or(false);
   let (friend, blocked) =
      STATE.with_borrow(|state| (state.friends.contains(&author_id), state.blocked.contains(&author_id)));
   let mut seen = Seen {
      mine: author_id == me,
      mentioned: everyone || mentions.iter().any(|user| id(user, "id") == Some(me)),
      friend,
      direct: guild.is_none() || matches!(id(json, "channel_type"), Some(1 | 3)),
      open: current_place().channel == Some(channel),
      muted: false,
      blocked,
   };
   let rules = Rules {
      friends:        options.friends,
      mentions:       options.mentions,
      dms:            options.dms,
      show_in_active: options.show_in_active,
      ignore_muted:   options.ignore_muted,
   };
   if !logic::wanted(&seen, &rules) {
      return;
   }
   let server = guild.unwrap_or(0).to_string();
   if options.ignore_muted {
      seen.muted = matches!(
         first(MUTED, vec![server.clone(), channel.to_string()]).await,
         Some(Cell::Integer(count)) if count > 0
      );
      if !logic::wanted(&seen, &rules) {
         return;
      }
   }
   let name = json
      .get("member")
      .and_then(|member| text(&member, "nick"))
      .or_else(|| text(&author, "global_name"))
      .or_else(|| text(&author, "username"))
      .unwrap_or_else(|| "Someone".to_owned());
   let title = match first(CHANNEL_NAME, vec![server, channel.to_string()]).await {
      Some(Cell::Text(channel)) if guild.is_some() => format!("{name} in #{channel}"),
      _ => name,
   };
   let people: Vec<(String, String)> = mentions
      .iter()
      .filter_map(|user| {
         let shown = text(user, "global_name").or_else(|| text(user, "username"))?;
         Some((id(user, "id")?.to_string(), shown))
      })
      .collect();
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
   let limit = options.length.clamp(10.0, 2000.0) as usize;
   let mut body = logic::format(&text(json, "content").unwrap_or_default(), &people, limit);
   if body.is_empty() {
      let files = json.get("attachments").map(|list| list.items().len()).unwrap_or(0);
      body = if files > 0 { format!("Sent {files} file(s)") } else { "Sent a message".to_owned() };
   }
   let avatar = text(&author, "avatar")
      .filter(|_| options.avatar)
      .map(|hash| format!("https://cdn.discordapp.com/avatars/{author_id}/{hash}.png?size=64"));
   match avatar {
      Some(url) => notify_picture(&title, Some(&body), options.sticky, &url, PictureShape::Circle),
      None => notify(&title, Some(&body), options.sticky),
   }
}
