mod logic;

use std::{
   cell::RefCell,
   collections::HashSet,
};

use logic::{
   Place,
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
   types::Place as Open,
   ui::{
      PictureShape,
      current_place,
      notify,
      notify_picture,
   },
};

const PREVIEW: usize = 120;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "respectDoNotDisturb", title = "Respect Do Not Disturb", description = "Hide notifications while your status is Do Not Disturb", default = false)]
   respect_dnd:     bool,
   #[setting(key = "directMessages", title = "Direct messages", description = "Show notifications for direct messages", default = true)]
   direct_messages: bool,
   #[setting(key = "groupMessages", title = "Group messages", description = "Show notifications for group messages", default = true)]
   group_messages:  bool,
   #[setting(key = "friendServerNotifications", title = "Friend server messages", description = "Show notifications when friends send messages in servers they share with you", default = true)]
   friends:         bool,
   #[setting(key = "ignoreUsers", title = "Ignore users", description = "User IDs (comma separated) to never show notifications for", default = "")]
   ignore_users:    String,
   #[setting(key = "notifyFor", title = "Notify for", description = "Channel IDs (comma separated) to always show notifications for", default = "")]
   notify_for:      String,
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Ready,
   Sessions,
   Friend,
   Unfriend,
   Message,
}

#[derive(Default)]
struct State {
   hooks:   Vec<Subscription>,
   friends: HashSet<u64>,
   open:    Option<u64>,
   dnd:     bool,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn id(json: &Value, key: &str) -> Option<u64> {
   json.get(key).and_then(|value| value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned()))
}

fn text(json: &Value, key: &str) -> Option<String> {
   json.get(key).and_then(|value| value.text())
}

/// Whether the session Discord treats as yours ("all", else the first) is on Do Not Disturb.
fn dnd(sessions: &[Value]) -> Option<bool> {
   let pick = sessions
      .iter()
      .find(|session| text(session, "session_id").as_deref() == Some("all"))
      .or_else(|| sessions.first())?;
   Some(text(pick, "status")? == "dnd")
}

struct ToastNotifications;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Show a toast notification whenever you receive a direct message",
   version: "0.2.0",
   author: "DavidHiFi",
   tags: Hook,
)]
impl Plugin for ToastNotifications {
   async fn init() -> Result<(), String> {
      let all = || Filter { channel: None, guild: None, author: None };
      let gateway = |err: GatewayError| err.name().to_owned();
      let mut hooks = Vec::new();
      for (hook, event) in [
         (Hook::Ready, "READY"),
         (Hook::Sessions, "SESSIONS_REPLACE"),
         (Hook::Friend, "RELATIONSHIP_ADD"),
         (Hook::Unfriend, "RELATIONSHIP_REMOVE"),
         (Hook::Message, "MESSAGE_CREATE"),
      ] {
         hooks.push(subscribe(hook.into(), event, all()).map_err(gateway)?);
      }
      let open = current_place().channel;
      STATE.with_borrow_mut(|state| {
         state.hooks = hooks;
         state.open = open;
      });
      Ok(())
   }

   async fn place_changed(place: Open) {
      STATE.with_borrow_mut(|state| state.open = place.channel);
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      let json = payload.json();
      match tag {
         Hook::Ready => {
            let friends = json
               .get("relationships")
               .map(|list| list.items())
               .unwrap_or_default()
               .into_iter()
               .filter(|rel| id(rel, "type") == Some(1))
               .filter_map(|rel| id(&rel, "id").or_else(|| id(&rel, "user_id")))
               .collect();
            let dnd = dnd(&json.get("sessions").map(|list| list.items()).unwrap_or_default());
            STATE.with_borrow_mut(|state| {
               state.friends = friends;
               state.dnd = dnd.unwrap_or(false);
            });
         },
         Hook::Sessions => {
            if let Some(dnd) = dnd(&json.items()) {
               STATE.with_borrow_mut(|state| state.dnd = dnd);
            }
         },
         Hook::Friend | Hook::Unfriend => {
            let Some(user) = id(&json, "id").or_else(|| id(&json, "user_id")) else { return };
            let friend = matches!(tag, Hook::Friend) && id(&json, "type") == Some(1);
            STATE.with_borrow_mut(|state| {
               if friend {
                  state.friends.insert(user);
               } else {
                  state.friends.remove(&user);
               }
            });
         },
         Hook::Message => message(&json),
      }
   }
}

fn message(json: &Value) {
   let Some(me) = current_user() else { return };
   let Some(author) = json.get("author") else { return };
   let (Some(author_id), Some(channel)) = (id(&author, "id"), id(json, "channel_id")) else {
      return;
   };
   let options = Options::load();
   let seen = STATE.with_borrow(|state| Seen {
      me,
      author: author_id,
      channel,
      open: state.open,
      place: Place::of(id(json, "channel_type"), id(json, "guild_id")),
      friend: state.friends.contains(&author_id),
      dnd: state.dnd,
   });
   let rules = Rules {
      direct_messages: options.direct_messages,
      group_messages:  options.group_messages,
      friends:         options.friends,
      respect_dnd:     options.respect_dnd,
      ignore_users:    logic::ids(&options.ignore_users),
      notify_for:      logic::ids(&options.notify_for),
   };
   if !logic::wanted(&seen, &rules) {
      return;
   }
   let name = json
      .get("member")
      .and_then(|member| text(&member, "nick"))
      .or_else(|| text(&author, "global_name"))
      .or_else(|| text(&author, "username"))
      .unwrap_or_else(|| "Someone".to_owned());
   let files = json.get("attachments").map(|list| list.items().len()).unwrap_or(0);
   let body = logic::preview(&text(json, "content").unwrap_or_default(), files, PREVIEW);
   match text(&author, "avatar") {
      Some(hash) => {
         let url = format!("https://cdn.discordapp.com/avatars/{author_id}/{hash}.png?size=64");
         notify_picture(&name, Some(&body), false, &url, PictureShape::Circle);
      },
      None => notify(&name, Some(&body), false),
   }
}
