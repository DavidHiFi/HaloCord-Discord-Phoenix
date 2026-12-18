mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use logic::{
   Level,
   Place,
   Rules,
   Seen,
   Verdict,
};
use sunbird::plugin::{
   gateway::{
      Filter,
      GatewayError,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      now,
   },
   json::Value,
   settings::{
      self,
      Choice,
      Kind,
      Select,
      Spec,
      SwitchSpec,
   },
   stores::{
      Cell,
      sql,
   },
   types::Place as Spot,
   ui::{
      Banner,
      Corner,
      Mounted,
      PictureShape,
      current_place,
      navigate,
      show_banner,
      toast,
   },
};

const EXAMPLE: &str = "exampleButton";

const MESSAGE: u32 = 0;
const FRIEND: u32 = 1;
const UNFRIEND: u32 = 2;
const SESSIONS: u32 = 3;
const LEVELS: u32 = 4;
/// Banners are tagged from here, one after another.
const BANNER: u32 = 100;

/// How long an answer about a channel's mutes and level is kept.
const KEEP_MS: u64 = 60_000;

/// What your notification settings say about one channel.
#[derive(Clone, Copy)]
struct Heard {
   muted: bool,
   level: Level,
   until: u64,
}

/// A banner on screen, and the message it opens.
struct Shown {
   tag:   u32,
   /// When it closes by itself.
   until: Option<u64>,
   opens: Option<(Option<u64>, u64, u64)>,
   _card: Mounted,
}

#[derive(Default)]
struct State {
   hooks:   Vec<Subscription>,
   friends: HashMap<u64, bool>,
   heard:   HashMap<(u64, u64), Heard>,
   /// Whether you are on Do Not Disturb, once Discord has said.
   dnd:     Option<bool>,
   shown:   Vec<Shown>,
   next:    u32,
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

fn spec(key: &str, title: &str, description: &str, kind: Kind) -> Spec {
   Spec {
      key: key.to_owned(),
      title: title.to_owned(),
      description: Some(description.to_owned()),
      kind,
   }
}

const fn on(default: bool) -> Kind {
   Kind::Switch(SwitchSpec { default, holds: None })
}

fn choices(options: &[(&str, &str)], default: &str) -> Kind {
   let options = options
      .iter()
      .map(|(value, label)| Choice {
         value: (*value).to_owned(),
         label: (*label).to_owned(),
      })
      .collect();
   Kind::Select(Select {
      options,
      default: default.to_owned(),
   })
}

fn define() {
   settings::define(&[
      spec(
         "position",
         "Position",
         "The position of the toast notification",
         choices(
            &[
               ("bottom-left", "Bottom Left"),
               ("top-left", "Top Left"),
               ("top-right", "Top Right"),
               ("bottom-right", "Bottom Right"),
            ],
            "bottom-left",
         ),
      ),
      spec(
         "timeout",
         "Timeout",
         "Time in seconds notifications will be shown for, 1 to 15",
         Kind::Number(5.0),
      ),
      spec(
         "opacity",
         "Opacity",
         "The visible opacity of the notification, 10 to 100",
         Kind::Number(100.0),
      ),
      spec(
         "maxNotifications",
         "Most at once",
         "Maximum number of notifications displayed at once, 1 to 5",
         Kind::Number(3.0),
      ),
      spec(
         "respectDoNotDisturb",
         "Respect Do Not Disturb",
         "Do not show notifications when your status is Do Not Disturb",
         on(false),
      ),
      spec("directMessages", "Direct messages", "Show notifications for direct messages", on(true)),
      spec("groupMessages", "Group messages", "Show notifications for group messages", on(true)),
      spec(
         "friendServerNotifications",
         "Friends in servers",
         "Show notifications when friends send messages in servers they share with you",
         on(true),
      ),
      spec(
         "friendActivity",
         "Friend requests",
         "Show notifications when someone sends you a friend request or becomes your friend",
         on(true),
      ),
      spec(
         "ignoreUsers",
         "Ignored people",
         "A list of user IDs (separate by commas) to ignore displaying notifications for",
         Kind::Text(String::new()),
      ),
      spec(
         "notifyFor",
         "Always these channels",
         "A list of channel IDs (separate by commas) to always receive notifications from",
         Kind::Text(String::new()),
      ),
      spec(
         "style",
         "Show as",
         "A banner with a picture, or a small note that cannot be clicked",
         choices(&[("banner", "Banner"), ("toast", "Small note")], "banner"),
      ),
      spec("ignoreBots", "Ignore bots", "Skip messages from bots", on(false)),
      spec("avatar", "Show avatar", "Put the sender's avatar on the banner", on(true)),
      spec("sticky", "Keep banners up", "Leave the banner until it is closed", on(false)),
      spec("length", "Preview length", "Characters of the message shown", Kind::Number(500.0)),
      spec(
         EXAMPLE,
         "Show Example Notification",
         "Show one now, with the settings above",
         Kind::Button(None),
      ),
   ]);
}

fn switch(key: &str, default: bool) -> bool {
   match settings::get(key) {
      settings::Value::Switch(on) => on,
      _ => default,
   }
}

fn written(key: &str) -> String {
   match settings::get(key) {
      settings::Value::Text(text) => text,
      _ => String::new(),
   }
}

fn number(key: &str, default: f64, low: f64, high: f64) -> f64 {
   match settings::get(key) {
      settings::Value::Number(number) if number.is_finite() => number.clamp(low, high),
      _ => default,
   }
}

fn corner() -> Corner {
   match written("position").as_str() {
      "top-left" => Corner::TopLeft,
      "top-right" => Corner::TopRight,
      "bottom-right" => Corner::BottomRight,
      _ => Corner::BottomLeft,
   }
}

/// Shows one banner, taking the oldest away when there are too many.
#[expect(
   clippy::cast_possible_truncation,
   clippy::cast_sign_loss,
   reason = "every number is clamped to a small range"
)]
fn show(title: &str, body: &str, picture: String, opens: Option<(Option<u64>, u64, u64)>) {
   if written("style") == "toast" {
      toast(&format!("{title}: {body}"));
      return;
   }
   let most = number("maxNotifications", 3.0, 1.0, 5.0) as u8;
   let lasts = if switch("sticky", false) {
      0
   } else {
      (number("timeout", 5.0, 1.0, 15.0) * 1000.0) as u32
   };
   let time = now();
   // The old cards are dropped after the borrow, as dropping one calls the host.
   let (tag, _gone) = STATE.with_borrow_mut(|state| {
      let (mut gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut state.shown)
         .into_iter()
         .partition(|shown| shown.until.is_some_and(|until| until <= time));
      state.shown = kept;
      let over = (state.shown.len() + 1).saturating_sub(usize::from(most));
      gone.extend(state.shown.drain(..over));
      let tag = BANNER + state.next;
      state.next = (state.next + 1) % 10_000;
      (tag, gone)
   });
   let banner = Banner {
      title:       title.to_owned(),
      body:        Some(body.to_owned()),
      picture:     switch("avatar", true).then_some((picture, PictureShape::Circle)),
      corner:      corner(),
      duration_ms: lasts,
      opacity:     number("opacity", 100.0, 10.0, 100.0) as u8,
      at_most:     most,
      pressable:   true,
   };
   if let Ok(card) = show_banner(tag, &banner) {
      STATE.with_borrow_mut(|state| {
         state.shown.push(Shown {
            tag,
            until: (lasts > 0).then(|| time + u64::from(lasts)),
            opens,
            _card: card,
         });
      });
   }
}

async fn row(query: &str, args: Vec<String>) -> Vec<Cell> {
   sql(query.to_owned(), args)
      .await
      .ok()
      .and_then(|rows| rows.rows.into_iter().next())
      .unwrap_or_default()
}

fn integer(cell: Option<&Cell>) -> Option<i64> {
   match cell {
      Some(Cell::Integer(number)) => Some(*number),
      _ => None,
   }
}

fn words(cell: Option<&Cell>) -> Option<String> {
   match cell {
      Some(Cell::Text(text)) if !text.is_empty() => Some(text.clone()),
      _ => None,
   }
}

/// From your notification settings in the client's cache: how many mutes cover the channel, the
/// level set on it, and its server's. Keys are padded to 20 digits; DMs sit under server 0.
const HEARD: &str = "SELECT
   COALESCE((SELECT json_extract(CAST(v AS TEXT), '$.muted') FROM user_guild_settings
      WHERE ?1 != '0' AND k = printf('%020d', ?1)), 0)
   + (SELECT COUNT(*) FROM user_guild_settings u, json_each(CAST(u.v AS TEXT), '$.channel_overrides') o
      WHERE u.k = printf('%020d', ?1) AND json_extract(o.value, '$.muted')
      AND json_extract(o.value, '$.channel_id') IN (?2,
         (SELECT json_extract(CAST(c.v AS TEXT), '$.parent_id') FROM channels c
            WHERE c.k = printf('%020d:%020d', ?1, ?2)))),
   (SELECT json_extract(o.value, '$.message_notifications')
      FROM user_guild_settings u, json_each(CAST(u.v AS TEXT), '$.channel_overrides') o
      WHERE u.k = printf('%020d', ?1) AND json_extract(o.value, '$.channel_id') = ?2 LIMIT 1),
   (SELECT COALESCE(json_extract(CAST(v AS TEXT), '$.message_notifications'), 3)
      FROM user_guild_settings WHERE k = printf('%020d', ?1))";

async fn heard(guild: u64, channel: u64) -> Heard {
   let time = now();
   let known = STATE.with_borrow(|state| state.heard.get(&(guild, channel)).copied());
   if let Some(known) = known.filter(|known| known.until > time) {
      return known;
   }
   let cells = row(HEARD, vec![guild.to_string(), channel.to_string()]).await;
   let fresh = Heard {
      muted: integer(cells.first()).is_some_and(|mutes| mutes > 0),
      level: Level::of(integer(cells.get(1)), integer(cells.get(2))),
      until: time + KEEP_MS,
   };
   STATE.with_borrow_mut(|state| {
      state.heard.retain(|_, heard| heard.until > time);
      state.heard.insert((guild, channel), fresh);
   });
   fresh
}

async fn is_friend(user: u64) -> bool {
   if let Some(known) = STATE.with_borrow(|state| state.friends.get(&user).copied()) {
      return known;
   }
   let cells = row(
      "SELECT json_extract(CAST(v AS TEXT), '$.type') FROM relationships WHERE k = ?1",
      vec![format!("{user:020}")],
   )
   .await;
   let friend = integer(cells.first()) == Some(1);
   STATE.with_borrow_mut(|state| state.friends.insert(user, friend));
   friend
}

/// Whether you are on Do Not Disturb. Discord only tells plugins when the status changes, so
/// until then the saved account settings answer.
async fn do_not_disturb() -> bool {
   if let Some(known) = STATE.with_borrow(|state| state.dnd) {
      return known;
   }
   let cells = row("SELECT v FROM user_settings_proto WHERE k = 'settings.preloaded'", Vec::new()).await;
   matches!(cells.first(), Some(Cell::Blob(saved)) if logic::saved_dnd(saved))
}

/// "Server › #channel", as above a server message.
async fn server_line(guild: u64, channel: u64) -> String {
   let cells = row(
      "SELECT (SELECT json_extract(CAST(v AS TEXT), '$.name') FROM guilds WHERE k = printf('%020d', ?1)),
         (SELECT json_extract(CAST(v AS TEXT), '$.name') FROM channels WHERE k = printf('%020d:%020d', ?1, ?2))",
      vec![guild.to_string(), channel.to_string()],
   )
   .await;
   let server = words(cells.first()).unwrap_or_else(|| "Unknown Server".to_owned());
   match words(cells.get(1)) {
      Some(channel) => format!("{server} \u{203A} #{channel}"),
      None => server,
   }
}

async fn group_line(channel: u64) -> String {
   let cells = row(
      "SELECT json_extract(CAST(v AS TEXT), '$.name') FROM channels WHERE k = printf('%020d:%020d', 0, ?1)",
      vec![channel.to_string()],
   )
   .await;
   words(cells.first()).map_or_else(|| "Group message".to_owned(), |name| logic::cut(&name, 20))
}

struct ToastNotifications;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [gateway],
   description: "Shows a toast notification whenever you receive a direct message, or a message your server settings would tell you about",
   version: "0.2.1",
   author: "DavidHiFi",
)]
impl Plugin for ToastNotifications {
   async fn init() -> Result<(), String> {
      define();
      let all = || Filter { channel: None, guild: None, author: None };
      let gateway = |err: GatewayError| err.name().to_owned();
      let mut hooks = Vec::new();
      for (tag, event) in [
         (MESSAGE, "MESSAGE_CREATE"),
         (FRIEND, "RELATIONSHIP_ADD"),
         (UNFRIEND, "RELATIONSHIP_REMOVE"),
         (SESSIONS, "SESSIONS_REPLACE"),
         (LEVELS, "USER_GUILD_SETTINGS_UPDATE"),
      ] {
         hooks.push(subscribe(tag, event, all()).map_err(gateway)?);
      }
      STATE.with_borrow_mut(|state| state.hooks = hooks);
      Ok(())
   }

   async fn account_switched(_user: u64) {
      let _gone = STATE.with_borrow_mut(|state| {
         state.friends.clear();
         state.heard.clear();
         state.dnd = None;
         std::mem::take(&mut state.shown)
      });
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let json = payload.json();
      match tag {
         MESSAGE => message(&json).await,
         FRIEND | UNFRIEND => {
            let Some(user) = id(&json, "id").or_else(|| id(&json, "user_id")) else { return };
            let kind = id(&json, "type").filter(|_| tag == FRIEND);
            STATE.with_borrow_mut(|state| state.friends.insert(user, kind == Some(1)));
            friend_activity(&json, user, kind);
         },
         SESSIONS => {
            let list = json.items();
            let all = list
               .iter()
               .find(|session| text(session, "session_id").as_deref() == Some("all"))
               .or_else(|| list.first());
            if let Some(status) = all.and_then(|session| text(session, "status")) {
               STATE.with_borrow_mut(|state| state.dnd = Some(status == "dnd"));
            }
         },
         LEVELS => STATE.with_borrow_mut(|state| state.heard.clear()),
         _ => {},
      }
   }

   async fn setting_pressed(key: String) {
      if key != EXAMPLE {
         return;
      }
      let Some(me) = current_user() else { return };
      let cells = row(
         "SELECT json_extract(CAST(v AS TEXT), '$.avatar') FROM users WHERE k = ?1",
         vec![format!("{me:020}")],
      )
      .await;
      let picture = logic::avatar(me, words(cells.first()).as_deref());
      show("Example Notification", "This is an example toast notification!", picture, None);
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Spot) {
      let gone = STATE.with_borrow_mut(|state| {
         let at = state.shown.iter().position(|shown| shown.tag == tag)?;
         Some(state.shown.remove(at))
      });
      if let (UiEvent::Press, Some((guild, channel, message))) = (event, gone.and_then(|shown| shown.opens)) {
         let _ = navigate(guild, channel, Some(message));
      }
   }
}

/// A friend request came in (type 3) or someone new became a friend (type 1).
fn friend_activity(json: &Value, user: u64, kind: Option<u64>) {
   let line = match kind {
      Some(3) => "sent you a friend request",
      Some(1) => "is now your friend",
      _ => return,
   };
   if !switch("friendActivity", true) {
      return;
   }
   let person = json.get("user");
   let name = person
      .as_ref()
      .and_then(|person| text(person, "global_name").or_else(|| text(person, "username")))
      .unwrap_or_else(|| "Someone".to_owned());
   let hash = person.as_ref().and_then(|person| text(person, "avatar"));
   show(&name, line, logic::avatar(user, hash.as_deref()), None);
}

async fn message(json: &Value) {
   let Some(me) = current_user() else { return };
   let Some(author) = json.get("author") else { return };
   let (Some(author_id), Some(channel)) = (id(&author, "id"), id(json, "channel_id")) else {
      return;
   };
   let guild = id(json, "guild_id");
   let seen = Seen {
      me,
      author: author_id,
      channel,
      place: Place::of(id(json, "channel_type"), guild),
      bot: author.get("bot").and_then(|bot| bot.boolean()).unwrap_or(false),
      open: current_place().channel == Some(channel),
   };
   let rules = Rules {
      dms:            switch("directMessages", true),
      groups:         switch("groupMessages", true),
      ignore_bots:    switch("ignoreBots", false),
      ignored_users:  logic::ids(&written("ignoreUsers")),
      always_channel: logic::ids(&written("notifyFor")),
   };
   let verdict = logic::verdict(&seen, &rules);
   let content = text(json, "content").unwrap_or_default();
   let server = guild.unwrap_or(0);
   let wanted = match verdict {
      Verdict::Skip => false,
      Verdict::Show => true,
      Verdict::UnlessMuted => !heard(0, channel).await.muted,
      Verdict::AsServer => {
         if switch("friendServerNotifications", true) && is_friend(author_id).await {
            true
         } else {
            let heard = heard(server, channel).await;
            logic::server_wants(heard.muted, heard.level, &content, me)
         }
      },
   };
   if !wanted || (switch("respectDoNotDisturb", false) && do_not_disturb().await) {
      return;
   }
   let name = json
      .get("member")
      .and_then(|member| text(&member, "nick"))
      .or_else(|| text(&author, "global_name"))
      .or_else(|| text(&author, "username"))
      .unwrap_or_else(|| "Someone".to_owned());
   let people: Vec<(u64, String)> = json
      .get("mentions")
      .map(|list| list.items())
      .unwrap_or_default()
      .iter()
      .filter_map(|user| {
         let shown = text(user, "global_name").or_else(|| text(user, "username"))?;
         Some((id(user, "id")?, shown))
      })
      .collect();
   let files = json.get("attachments").map_or(0, |list| list.items().len());
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
   let limit = number("length", 500.0, 10.0, 2000.0) as usize;
   let body = logic::preview(&logic::plain(&content, &people), files, limit);
   let (title, body) = match seen.place {
      Place::Dm => (name, body),
      Place::Group => (group_line(channel).await, format!("{name}: {body}")),
      Place::Server => (server_line(server, channel).await, format!("{name}: {body}")),
   };
   let picture = logic::avatar(author_id, text(&author, "avatar").as_deref());
   show(&title, &body, picture, id(json, "id").map(|message| (guild, channel, message)));
}
