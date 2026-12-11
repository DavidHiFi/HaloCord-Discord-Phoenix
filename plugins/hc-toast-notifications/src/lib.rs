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
   ui::{
      PictureShape,
      notify,
      notify_picture,
      toast,
   },
};

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum Style {
   #[choice(value = "banner", label = "Windows banner")]
   Banner,
   #[choice(value = "toast", label = "Small note inside Discord")]
   Toast,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "style", title = "Show as", description = "A desktop banner or a small note inside Discord", default = Style::Banner)]
   style:         Style,
   #[setting(key = "dms", title = "Direct messages", description = "Show messages from DMs", default = true)]
   dms:           bool,
   #[setting(key = "groups", title = "Group DMs", description = "Show messages from group DMs", default = true)]
   groups:        bool,
   #[setting(key = "friends", title = "Friends in servers", description = "Show messages friends send in servers you share", default = false)]
   friends:       bool,
   #[setting(key = "friendActivity", title = "Friend requests", description = "Show a banner when someone sends you a friend request or becomes your friend", default = true)]
   activity:      bool,
   #[setting(key = "ignoreBots", title = "Ignore bots", description = "Skip messages from bots", default = true)]
   ignore_bots:   bool,
   #[setting(key = "avatar", title = "Show avatar", description = "Put the sender's avatar on the banner", default = true)]
   avatar:        bool,
   #[setting(key = "sticky", title = "Keep banners up", description = "Leave the banner until it is closed", default = false)]
   sticky:        bool,
   #[setting(key = "length", title = "Preview length", description = "Characters of the message shown", default = 120.0)]
   length:        f64,
   #[setting(key = "ignoredUsers", title = "Ignored people", description = "User ids never shown, separated by commas", default = "")]
   ignored_users: String,
   #[setting(key = "alwaysChannels", title = "Always these channels", description = "Channel ids always shown, separated by commas", default = "")]
   always:        String,
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Ready,
   Friend,
   Unfriend,
   Message,
}

#[derive(Default)]
struct State {
   hooks:   Vec<Subscription>,
   friends: HashSet<u64>,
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

struct ToastNotifications;

#[sunbird_sdk::plugin(
   name: "Toast Notifications",
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Shows a banner for new messages and friend requests, with filters for DMs, group DMs and friends in servers",
   version: "0.1.0",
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
         (Hook::Friend, "RELATIONSHIP_ADD"),
         (Hook::Unfriend, "RELATIONSHIP_REMOVE"),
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
            let friends = json
               .get("relationships")
               .map(|list| list.items())
               .unwrap_or_default()
               .into_iter()
               .filter(|rel| id(rel, "type") == Some(1))
               .filter_map(|rel| id(&rel, "id").or_else(|| id(&rel, "user_id")))
               .collect();
            STATE.with_borrow_mut(|state| state.friends = friends);
         },
         Hook::Friend | Hook::Unfriend => {
            let Some(user) = id(&json, "id").or_else(|| id(&json, "user_id")) else { return };
            let friend = matches!(tag, Hook::Friend) && id(&json, "type") == Some(1);
            let fresh = STATE.with_borrow_mut(|state| {
               if friend {
                  state.friends.insert(user)
               } else {
                  state.friends.remove(&user);
                  false
               }
            });
            if matches!(tag, Hook::Friend) {
               friend_activity(&json, user, fresh);
            }
         },
         Hook::Message => message(&json),
      }
   }
}

/// A friend request came in (type 3) or someone new became a friend (type 1).
fn friend_activity(json: &Value, user: u64, fresh: bool) {
   let options = Options::load();
   let kind = id(json, "type");
   let line = match kind {
      Some(3) => "sent you a friend request",
      Some(1) if fresh => "is now your friend",
      _ => return,
   };
   if !options.activity {
      return;
   }
   let person = json.get("user");
   let name = person
      .as_ref()
      .and_then(|person| text(person, "global_name").or_else(|| text(person, "username")))
      .unwrap_or_else(|| "Someone".to_owned());
   let body = format!("{name} {line}");
   match options.style {
      Style::Toast => toast(&body),
      Style::Banner => {
         let avatar = person
            .as_ref()
            .and_then(|person| text(person, "avatar"))
            .filter(|_| options.avatar)
            .map(|hash| format!("https://cdn.discordapp.com/avatars/{user}/{hash}.png?size=64"));
         match avatar {
            Some(url) => notify_picture(&name, Some(line), options.sticky, &url, PictureShape::Circle),
            None => notify(&name, Some(line), options.sticky),
         }
      },
   }
}

fn message(json: &Value) {
   let Some(me) = current_user() else { return };
   let Some(author) = json.get("author") else { return };
   let (Some(author_id), Some(channel)) = (id(&author, "id"), id(json, "channel_id")) else {
      return;
   };
   let options = Options::load();
   let seen = Seen {
      me,
      author: author_id,
      channel,
      place: Place::of(id(json, "channel_type"), id(json, "guild_id")),
      bot: author.get("bot").and_then(|bot| bot.boolean()).unwrap_or(false),
      friend: STATE.with_borrow(|state| state.friends.contains(&author_id)),
   };
   let rules = Rules {
      dms:            options.dms,
      groups:         options.groups,
      friends:        options.friends,
      ignore_bots:    options.ignore_bots,
      ignored_users:  logic::ids(&options.ignored_users),
      always_channel: logic::ids(&options.always),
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
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
   let limit = options.length.clamp(10.0, 2000.0) as usize;
   let body = logic::preview(&text(json, "content").unwrap_or_default(), files, limit);
   match options.style {
      Style::Toast => toast(&format!("{name}: {body}")),
      Style::Banner => {
         let avatar = text(&author, "avatar")
            .filter(|_| options.avatar)
            .map(|hash| format!("https://cdn.discordapp.com/avatars/{author_id}/{hash}.png?size=64"));
         match avatar {
            Some(url) => notify_picture(&name, Some(&body), options.sticky, &url, PictureShape::Circle),
            None => notify(&name, Some(&body), options.sticky),
         }
      },
   }
}
