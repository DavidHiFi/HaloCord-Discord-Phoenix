mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::current_user,
   json::Value,
   log::{
      Level,
      write,
   },
   stores::{
      Cell,
      sql,
   },
   types::Place,
   ui::{
      Panel,
      PanelButton,
      UserPanel,
      add_user_panel,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showPanel",
      title = "Show the viewer panel",
      description = "Show who is watching above your account bar while you share your screen",
      default = true
   )]
   show_panel:   bool,
   #[setting(
      key = "showWhenEmpty",
      title = "Show it with no viewers",
      description = "Keep the panel up while no one is watching yet",
      default = true
   )]
   show_empty:   bool,
   #[setting(
      key = "namesShown",
      title = "Names to list",
      description = "How many viewer names the panel lists before saying how many more there are",
      default = 6.0
   )]
   names_shown:  f64,
   #[setting(
      key = "hideButton",
      title = "Show a hide button",
      description = "Add a button that hides the panel until the viewers change",
      default = true
   )]
   hide_button:  bool,
   #[setting(
      key = "toastJoins",
      title = "Say when someone starts watching",
      description = "Show a short message when someone joins your stream",
      default = false
   )]
   toast_joins:  bool,
   #[setting(
      key = "toastLeaves",
      title = "Say when someone stops watching",
      description = "Show a short message when someone leaves your stream",
      default = false
   )]
   toast_leaves: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Created,
   Updated,
   Deleted,
   Hide,
}

#[derive(Default)]
struct State {
   hooks:   Vec<Subscription>,
   panel:   Option<UserPanel>,
   /// The stream of yours being watched, by its key.
   stream:  Option<String>,
   viewers: Vec<u64>,
   hidden:  bool,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::default();
}

fn ids(json: &Value) -> Vec<u64> {
   json
      .get("viewer_ids")
      .map(|list| {
         list
            .items()
            .iter()
            .filter_map(|id| id.text().and_then(|text| text.parse().ok()).or_else(|| id.unsigned()))
            .collect()
      })
      .unwrap_or_default()
}

fn mine(key: &str) -> bool {
   logic::streamer(key).is_some_and(|user| Some(user) == current_user())
}

fn cell_text(cell: Cell) -> Option<String> {
   match cell {
      Cell::Text(text) => Some(text),
      Cell::Blob(bytes) => String::from_utf8(bytes).ok(),
      _ => None,
   }
}

async fn name(user: u64) -> String {
   let query = "SELECT json_extract(CAST(v AS TEXT), '$.global_name'), \
                json_extract(CAST(v AS TEXT), '$.username') FROM users WHERE k = ? LIMIT 1";
   let row = match sql(query.to_owned(), vec![format!("{user:020}")]).await {
      Ok(rows) => rows.rows.into_iter().next(),
      Err(err) => {
         write(Level::Warn, &format!("cache query failed: {err}"));
         None
      },
   };
   let mut cells = row.unwrap_or_default().into_iter().map(cell_text);
   let global = cells.next().flatten();
   let username = cells.next().flatten();
   logic::shown_name(global.as_deref(), username.as_deref())
}

async fn names(users: &[u64]) -> Vec<String> {
   let mut out = Vec::with_capacity(users.len());
   for &user in users {
      out.push(name(user).await);
   }
   out
}

async fn draw() {
   let options = Options::load();
   let (live, viewers, hidden) = STATE.with_borrow(|state| {
      (state.stream.is_some(), state.viewers.clone(), state.hidden)
   });
   let wanted = live && options.show_panel && !hidden && (options.show_empty || !viewers.is_empty());
   if !wanted {
      STATE.with_borrow_mut(|state| state.panel = None);
      return;
   }
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a small count")]
   let shown = options.names_shown.clamp(1.0, 50.0) as usize;
   let listed = names(&viewers).await;
   let mut buttons = Vec::new();
   if options.hide_button {
      buttons.push(PanelButton {
         tag:    Hook::Hide.into(),
         label:  "Hide".to_owned(),
         icon:   None,
         active: false,
      });
   }
   let panel = Panel {
      image: None,
      title: logic::title(viewers.len()),
      subtitle: logic::names(&listed, shown),
      progress: None,
      buttons,
   };
   STATE.with_borrow_mut(|state| match &state.panel {
      Some(shown) => shown.update(Some(&panel)),
      None => match add_user_panel(Some(&panel)) {
         Ok(added) => state.panel = Some(added),
         Err(err) => write(Level::Info, &format!("no viewer panel: {err:?}")),
      },
   });
}

async fn tell(joined: &[u64], left: &[u64]) {
   let options = Options::load();
   if options.toast_joins && !joined.is_empty() {
      toast(&format!("{} started watching your stream", logic::names(&names(joined).await, 3)));
   }
   if options.toast_leaves && !left.is_empty() {
      toast(&format!("{} stopped watching your stream", logic::names(&names(left).await, 3)));
   }
}

async fn seen(payload: &Payload, ended: bool) {
   let json = payload.json();
   let Some(key) = json.get("stream_key").and_then(|key| key.text()) else {
      return;
   };
   if !mine(&key) {
      return;
   }
   if ended {
      STATE.with_borrow_mut(|state| {
         if state.stream.as_deref() == Some(key.as_str()) {
            state.stream = None;
            state.viewers.clear();
            state.hidden = false;
         }
      });
      draw().await;
      return;
   }
   let now = ids(&json);
   let (joined, left) = STATE.with_borrow_mut(|state| {
      let same = state.stream.as_deref() == Some(key.as_str());
      let before = if same { std::mem::take(&mut state.viewers) } else { Vec::new() };
      let changes = logic::changes(&before, &now);
      if !same || !changes.0.is_empty() || !changes.1.is_empty() {
         state.hidden = false;
      }
      state.stream = Some(key.clone());
      state.viewers.clone_from(&now);
      changes
   });
   tell(&joined, &left).await;
   draw().await;
}

struct WhosWatching;

#[sunbird_sdk::plugin(
   settings: Options,
   tags: Hook,
   grants: [gateway],
   description: "Lists who is watching your screen share in a panel above your account bar",
   version: "0.1.0",
   author: "HaloCord (from Equicord's WhosWatching by Fres and thororen)",
)]
impl Plugin for WhosWatching {
   async fn init() -> Result<(), String> {
      let events = [
         (Hook::Created, "STREAM_CREATE"),
         (Hook::Updated, "STREAM_UPDATE"),
         (Hook::Deleted, "STREAM_DELETE"),
      ];
      let mut hooks = Vec::with_capacity(events.len());
      for (hook, event) in events {
         let filter = Filter {
            channel: None,
            guild:   None,
            author:  None,
         };
         match subscribe(hook.into(), event, filter) {
            Ok(subscription) => hooks.push(subscription),
            Err(err) => write(Level::Info, &format!("no {event}: {}", err.name())),
         }
      }
      if hooks.is_empty() {
         return Err("This Discord build sends no stream events".to_owned());
      }
      STATE.with_borrow_mut(|state| state.hooks = hooks);
      Ok(())
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      match tag {
         Hook::Created | Hook::Updated => seen(payload, false).await,
         Hook::Deleted => seen(payload, true).await,
         Hook::Hide => {},
      }
   }

   async fn ui_event(tag: Hook, event: UiEvent, _place: Place) {
      if tag == Hook::Hide && matches!(event, UiEvent::Press) {
         STATE.with_borrow_mut(|state| state.hidden = true);
         draw().await;
      }
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      draw().await;
   }
}
