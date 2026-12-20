mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use logic::Watchers;
use sunbird::plugin::{
   commands::{
      Argument,
      Command,
      Outcome,
      declare,
   },
   gateway::{
      Filter,
      GatewayError,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      defer,
   },
   json::{
      Kind,
      Value,
   },
   stores::{
      Cell,
      sql,
   },
   types::Place,
   ui::{
      Panel,
      UserPanel,
      add_user_panel,
      notify,
   },
};
use sunbird_sdk::Event;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showPanel",
      title = "Show who's watching",
      description = "While you stream, show who is watching in a small panel above your account",
      default = true
   )]
   panel:  bool,
   #[setting(
      key = "showFaces",
      title = "Show their pictures",
      description = "Draw a row of the viewers' profile pictures in the panel, as Discord's viewer list does",
      default = true
   )]
   faces:  bool,
   #[setting(
      key = "maxShown",
      title = "Names shown",
      description = "How many viewers the panel names before it says how many more",
      default = 3.0
   )]
   most:   f64,
   #[setting(
      key = "joinNotice",
      title = "Tell me when someone starts watching",
      description = "Show a notice when someone opens your stream",
      default = true
   )]
   joins:  bool,
   #[setting(
      key = "leaveNotice",
      title = "Tell me when someone stops watching",
      description = "Show a notice when someone closes your stream",
      default = false
   )]
   leaves: bool,
   #[setting(
      key = "sticky",
      title = "Keep notices open",
      description = "Leave each notice up until you close it",
      default = false
   )]
   sticky: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Ready,
   Voice,
   Stream,
   StreamGone,
   Watching,
   Draw,
}

#[derive(Default)]
struct State {
   me:       u64,
   watchers: Watchers,
   names:    HashMap<u64, String>,
   /// Each viewer's picture URL, from the gateway or the client's cache.
   faces:    HashMap<u64, String>,
   /// Notices still to show: (user, started watching).
   pending:  Vec<(u64, bool)>,
   panel:    Option<UserPanel>,
   hooks:    Vec<Subscription>,
   command:  Option<Command>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::default();
}

fn id(json: &Value, key: &str) -> Option<u64> {
   json.get(key).and_then(|inner| inner.unsigned())
}

fn text(json: &Value, key: &str) -> Option<String> {
   json.get(key)?.text().filter(|text| !text.is_empty())
}

/// Remembers a name and picture from a voice state's member: the server nickname, else the
/// display name, and the server picture, else the account's.
fn learn(state: &mut State, json: &Value) {
   let Some(member) = json.get("member") else {
      return;
   };
   let Some(user) = member.get("user") else {
      return;
   };
   let name = text(&member, "nick")
      .or_else(|| text(&user, "global_name"))
      .or_else(|| text(&user, "username"));
   let Some(user_id) = id(&user, "id") else {
      return;
   };
   if let Some(name) = name {
      state.names.insert(user_id, name);
   }
   let face = logic::avatar_url(
      user_id,
      id(json, "guild_id"),
      text(&user, "avatar").as_deref(),
      text(&member, "avatar").as_deref(),
   );
   state.faces.insert(user_id, face);
}

/// Someone's picture from the gateway, else the client's cache of users, else the default one.
async fn face_of(user: u64) -> String {
   if let Some(face) = STATE.with_borrow(|state| state.faces.get(&user).cloned()) {
      return face;
   }
   let hash = sql(
      "SELECT json_extract(CAST(v AS TEXT), '$.avatar') FROM users WHERE k = ? LIMIT 1".to_owned(),
      vec![format!("{user:020}")],
   )
   .await
   .ok()
   .and_then(|rows| rows.rows.into_iter().next()?.into_iter().next());
   let hash = match hash {
      Some(Cell::Text(hash)) => Some(hash),
      _ => None,
   };
   let face = logic::avatar_url(user, None, hash.as_deref(), None);
   STATE.with_borrow_mut(|state| state.faces.insert(user, face.clone()));
   face
}

/// Someone's name from the gateway, else the client's cache of users and members.
async fn name_of(user: u64) -> String {
   if let Some(name) = STATE.with_borrow(|state| state.names.get(&user).cloned()) {
      return name;
   }
   let queries = [
      (
         "SELECT coalesce(json_extract(CAST(v AS TEXT), '$.global_name'), \
          json_extract(CAST(v AS TEXT), '$.username')) FROM users WHERE k = ? LIMIT 1",
         format!("{user:020}"),
      ),
      (
         "SELECT coalesce(json_extract(CAST(v AS TEXT), '$.nick'), \
          json_extract(CAST(v AS TEXT), '$.user.global_name'), \
          json_extract(CAST(v AS TEXT), '$.user.username')) FROM members WHERE k LIKE ? LIMIT 1",
         format!("%:{user:020}"),
      ),
   ];
   for (query, key) in queries {
      let cell = sql(query.to_owned(), vec![key])
         .await
         .ok()
         .and_then(|rows| rows.rows.into_iter().next()?.into_iter().next());
      if let Some(Cell::Text(name)) = cell
         && !name.is_empty()
      {
         STATE.with_borrow_mut(|state| state.names.insert(user, name.clone()));
         return name;
      }
   }
   format!("User {user}")
}

async fn viewer_names() -> Vec<String> {
   let viewers = STATE.with_borrow(|state| state.watchers.viewers().to_vec());
   let mut names = Vec::with_capacity(viewers.len());
   for user in viewers {
      names.push(name_of(user).await);
   }
   names
}

/// Shows the waiting notices and redraws the panel. Runs deferred, since a gateway hook holds
/// the store the name lookups read.
async fn refresh() {
   let options = Options::load();
   let pending = STATE.with_borrow_mut(|state| std::mem::take(&mut state.pending));
   for (user, joined) in pending {
      if (joined && !options.joins) || (!joined && !options.leaves) {
         continue;
      }
      let name = name_of(user).await;
      let body = if joined { "Started watching your stream" } else { "Stopped watching your stream" };
      notify(&name, Some(body), options.sticky);
   }
   let streaming = STATE.with_borrow(|state| state.watchers.streaming());
   let viewers = STATE.with_borrow(|state| state.watchers.viewers().to_vec());
   if !(streaming && options.panel) || viewers.is_empty() {
      STATE.with_borrow(|state| {
         if let Some(panel) = &state.panel {
            panel.faces(&[], 0);
            panel.update(None);
         }
      });
      return;
   }
   let mut faces = Vec::new();
   if options.faces {
      for user in &viewers {
         faces.push(face_of(*user).await);
      }
   }
   // Hand off to the runtime's inline Go Live watcher row (left of the [X] stop-stream icon).
   let panel = Panel {
      image:    None,
      title:    "__hc_stream_watchers__".to_owned(),
      subtitle: viewers.len().to_string(),
      progress: None,
      buttons:  Vec::new(),
   };
   STATE.with_borrow_mut(|state| {
      match &state.panel {
         Some(shown) => shown.update(Some(&panel)),
         None => state.panel = add_user_panel(Some(&panel)).ok(),
      }
      if let Some(shown) = &state.panel {
         shown.faces(&faces, 0);
      }
   });
}

struct WhosWatching;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   tags: Hook,
   grants: [gateway],
   description: "Shows who is watching your stream in a panel above your account, adds /watching, and tells you when someone starts watching",
   version: "0.2.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for WhosWatching {
   async fn init() -> Result<(), String> {
      let all = || Filter { channel: None, guild: None, author: None };
      // Stream events are not in the SDK's list, so they go by name like Halo Bridge's.
      let mut hooks = Vec::new();
      for (hook, event) in [
         (Hook::Ready, Event::Ready.name()),
         (Hook::Voice, Event::VoiceStateUpdate.name()),
         (Hook::Stream, "STREAM_CREATE"),
         (Hook::Stream, "STREAM_UPDATE"),
         (Hook::StreamGone, "STREAM_DELETE"),
      ] {
         hooks.push(subscribe(hook.into(), event, all()).map_err(|err: GatewayError| {
            format!("{event}: {}", err.name())
         })?);
      }
      let command = declare(
         Hook::Watching.into(),
         "watching",
         "Lists who is watching your stream",
         None,
         &[],
      )
      .map_err(|err| format!("/watching: {err:?}"))?;
      STATE.with_borrow_mut(|state| {
         state.hooks = hooks;
         state.command = Some(command);
         state.me = current_user().unwrap_or(0);
      });
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      refresh().await;
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      let json = payload.json();
      let redraw = STATE.with_borrow_mut(|state| {
         if state.me == 0 {
            state.me = current_user().unwrap_or(0);
         }
         match tag {
            Hook::Ready => {
               if let Some(me) = json.get("user").and_then(|user| id(&user, "id")) {
                  state.me = me;
               }
               state.watchers.clear();
               state.pending.clear();
               true
            },
            Hook::Voice => {
               learn(state, &json);
               false
            },
            Hook::Stream => {
               let Some(key) = text(&json, "stream_key") else {
                  return false;
               };
               let viewers: Option<Vec<u64>> = json
                  .get("viewer_ids")
                  .filter(|list| list.kind() == Kind::Array)
                  .map(|list| list.items().iter().filter_map(Value::unsigned).collect());
               let me = state.me;
               let Some(change) = state.watchers.update(&key, viewers.as_deref(), me) else {
                  return false;
               };
               state.pending.extend(change.joined.into_iter().map(|user| (user, true)));
               state.pending.extend(change.left.into_iter().map(|user| (user, false)));
               true
            },
            Hook::StreamGone => {
               text(&json, "stream_key").is_some_and(|key| state.watchers.end(&key))
            },
            Hook::Watching | Hook::Draw => false,
         }
      });
      if redraw {
         defer(Hook::Draw.into(), 0);
      }
   }

   async fn deferred(_tag: Hook, _id: u64) {
      refresh().await;
   }

   async fn command_with(_tag: Hook, _arguments: Vec<Argument>, _place: Place) -> Outcome {
      let streaming = STATE.with_borrow(|state| state.watchers.streaming());
      Outcome::Reply(logic::reply(streaming, &viewer_names().await))
   }
}
