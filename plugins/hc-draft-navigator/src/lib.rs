//! Draft Navigator (Equicord's DraftNavigator): a chat bar button opens every unsent draft, with a
//! search over channel names, servers and draft text, a preview of each draft and a Jump button.
//! Drafts come from the client's own `drafts` cache table; channel, server and people names from its
//! `channels`, `guilds` and `users` tables. `/drafts` opens it too, standing in for the original's
//! toolbox entry.

mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use logic::{
   Draft,
   Entry,
};
use sunbird::plugin::{
   commands::{
      Argument,
      Command,
      Outcome,
      declare,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   stores::{
      Cell,
      sql,
   },
   types::{
      Icon,
      Place,
   },
   ui::{
      Align,
      Button,
      ButtonStyle,
      Component,
      Dialog,
      DialogSize,
      Input,
      InputStyle,
      Mounted,
      Node,
      Scroll,
      Space,
      Stack,
      Text,
      TextStyle,
      UiError,
      mount,
      navigate,
      open_dialog,
      toast,
   },
};
use sunbird_sdk::Slot;

const OPEN: u32 = 1;
const ROOT: u32 = 2;
const SEARCH: u32 = 3;
const CLOSE: u32 = 4;
/// Jump buttons are `JUMP + index` into the shown list.
const JUMP: u32 = 100;
const MOST: usize = 500;
const PREVIEW: usize = 500;

#[derive(Default)]
struct State {
   button:  Option<Mounted>,
   command: Option<Command>,
   dialog:  Option<Mounted>,
   /// The column holding the count line and the list, refilled as the search changes.
   body:    Option<Node>,
   parts:   Vec<Node>,
   all:     Vec<Entry>,
   shown:   Vec<Entry>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::default();
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack {
      gap,
      align,
      wrap: false,
   }
}

fn text(value: String, style: TextStyle) -> Result<Node, UiError> {
   Node::create(ROOT, &Component::Text(Text {
      value,
      style,
      color: None,
   }))
}

fn button(tag: u32, label: &str, style: ButtonStyle, disabled: bool) -> Result<Node, UiError> {
   Node::create(tag, &Component::Button(Button {
      label: label.to_owned(),
      icon: None,
      style,
      active: false,
      disabled,
   }))
}

fn cell_text(cell: Option<&Cell>) -> Option<String> {
   match cell? {
      Cell::Text(text) => Some(text.clone()),
      Cell::Integer(number) => Some(number.to_string()),
      Cell::Blob(bytes) => String::from_utf8(bytes.clone()).ok(),
      _ => None,
   }
}

fn snowflake(value: &Value) -> Option<u64> {
   value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
}

async fn one(query: &str, key: String) -> Option<Value> {
   let rows = sql(query.to_owned(), vec![key]).await.ok()?;
   Value::parse(&cell_text(rows.rows.first().and_then(|row| row.first()))?)
}

async fn channel(id: u64) -> Option<Value> {
   one("SELECT CAST(v AS TEXT) FROM channels WHERE k LIKE ? LIMIT 1", format!("%:{id:020}")).await
}

async fn person(id: u64) -> String {
   let rows = sql(
      "SELECT COALESCE(json_extract(CAST(v AS TEXT), '$.global_name'), json_extract(CAST(v AS TEXT), '$.username')) FROM users WHERE k = ? LIMIT 1"
         .to_owned(),
      vec![format!("{id:020}")],
   )
   .await
   .ok();
   rows.and_then(|rows| cell_text(rows.rows.first().and_then(|row| row.first())))
      .filter(|name| !name.is_empty())
      .unwrap_or_else(|| id.to_string())
}

/// One draft row as `logic::draft` reads it: a JSON object, a JSON string or plain text.
fn parse(key: &str, raw: &str) -> Option<Draft> {
   match Value::parse(raw) {
      Some(json) => match json.text() {
         Some(plain) => logic::draft(key, Some(&plain), &[]),
         None => {
            let fields: Vec<(String, String)> = json
               .entries()
               .into_iter()
               .map(|(name, value)| (name, value.text().unwrap_or_else(|| value.to_text())))
               .collect();
            logic::draft(key, None, &fields)
         },
      },
      None => logic::draft(key, Some(raw), &[]),
   }
}

/// The name and place a draft's channel is shown under, as the original words them.
async fn describe(draft: Draft) -> Entry {
   let Some(json) = channel(draft.channel).await else {
      let (name, location) = logic::unknown(draft.channel);
      return Entry { draft, guild: None, name, location, known: false };
   };
   let name = json.get("name").and_then(|name| name.text()).filter(|name| !name.is_empty());
   let kind = json.get("type").and_then(|kind| kind.integer()).unwrap_or(0);
   let guild = json.get("guild_id").as_ref().and_then(snowflake);
   if guild.is_none() || matches!(kind, 1 | 3) {
      let mut people = Vec::new();
      for key in ["recipient_ids", "recipients"] {
         for item in json.get(key).map(|list| list.items()).unwrap_or_default() {
            let id = snowflake(&item).or_else(|| item.get("id").as_ref().and_then(snowflake));
            if let Some(id) = id {
               people.push(person(id).await);
            }
         }
      }
      let recipients = people.join(", ");
      let name = name.or((!recipients.is_empty()).then_some(recipients)).unwrap_or_else(|| "Direct message".to_owned());
      let location = if kind == 3 { "Group message" } else { "Direct message" }.to_owned();
      return Entry { draft, guild: None, name, location, known: true };
   }
   let server = match guild {
      Some(guild) => one("SELECT CAST(v AS TEXT) FROM guilds WHERE k = ?", format!("{guild:020}"))
         .await
         .and_then(|json| json.get("name").or_else(|| json.get("properties").and_then(|p| p.get("name"))))
         .and_then(|name| name.text())
         .filter(|name| !name.is_empty()),
      None => None,
   }
   .unwrap_or_else(|| "Server".to_owned());
   let category = match json.get("parent_id").as_ref().and_then(snowflake) {
      Some(parent) => channel(parent).await.and_then(|json| json.get("name")?.text()),
      None => None,
   };
   Entry {
      name: format!("#{}", name.unwrap_or_else(|| draft.channel.to_string())),
      location: logic::place(&server, category.as_deref()),
      draft,
      guild,
      known: true,
   }
}

async fn load() -> Result<Vec<Entry>, String> {
   let rows = sql(format!("SELECT k, CAST(v AS TEXT) FROM drafts LIMIT {MOST}"), Vec::new()).await?;
   let mut list = Vec::new();
   let mut skipped = 0;
   for row in &rows.rows {
      let (Some(key), Some(raw)) = (cell_text(row.first()), cell_text(row.get(1))) else {
         continue;
      };
      match parse(&key, &raw) {
         Some(draft) => list.push(describe(draft).await),
         None => skipped += 1,
      }
   }
   if skipped > 0 {
      write(Level::Info, &format!("Draft Navigator: skipped {skipped} empty or unreadable draft rows"));
   }
   logic::sort(&mut list);
   Ok(list)
}

/// The count line and the list for `query`, put in the dialog's body column.
fn fill(query: &str) -> Result<(), UiError> {
   let (body, all) = STATE.with_borrow_mut(|state| (state.body.take(), state.all.clone()));
   let Some(body) = body else {
      return Ok(());
   };
   let result = (|| {
      for part in STATE.with_borrow_mut(|state| std::mem::take(&mut state.parts)) {
         body.remove(&part);
      }
      let shown: Vec<Entry> = all.iter().filter(|entry| logic::matches(entry, query)).cloned().collect();
      let searching = !query.trim().is_empty();
      let mut parts = vec![text(logic::count(if searching { shown.len() } else { all.len() }, all.len()), TextStyle::Muted)?];
      if shown.is_empty() {
         let empty = if all.is_empty() { "No unsent drafts." } else { "No matching drafts." };
         parts.push(text(empty.to_owned(), TextStyle::Muted)?);
      } else {
         let scroll = Node::create(ROOT, &Component::Scroll(Scroll {
            max_height: Some(520),
            columns:    1,
         }))?;
         for (at, entry) in shown.iter().enumerate() {
            let row = Node::create(ROOT, &Component::Row(stack(Space::Sm, Align::Center)))?;
            let words = Node::create(ROOT, &Component::Column(stack(Space::Xs, Align::Stretch)))?;
            words.insert(&text(entry.name.clone(), TextStyle::Label)?, None);
            words.insert(&text(entry.location.clone(), TextStyle::Muted)?, None);
            words.insert(&text(logic::preview(&entry.draft.text, PREVIEW), TextStyle::Body)?, None);
            row.insert(&words, None);
            row.insert(&button(JUMP + at as u32, "Jump", ButtonStyle::Secondary, !entry.known)?, None);
            scroll.insert(&row, None);
            scroll.insert(&Node::create(ROOT, &Component::Divider)?, None);
         }
         parts.push(scroll);
      }
      for part in &parts {
         body.insert(part, None);
      }
      STATE.with_borrow_mut(|state| {
         state.parts = parts;
         state.shown = shown;
      });
      Ok(())
   })();
   STATE.with_borrow_mut(|state| state.body = Some(body));
   result
}

async fn show() {
   let all = match load().await {
      Ok(all) => all,
      Err(err) => {
         write(Level::Warn, &format!("Draft Navigator: could not read drafts ({err})"));
         toast("Draft Navigator: could not read your drafts");
         return;
      },
   };
   close();
   let opened = (|| {
      let root = Node::create(ROOT, &Component::Column(stack(Space::Sm, Align::Stretch)))?;
      root.insert(
         &Node::create(SEARCH, &Component::Input(Input {
            initial:     String::new(),
            placeholder: "Search channels, servers, or draft text".to_owned(),
            style:       InputStyle::Search,
            multiline:   false,
         }))?,
         None,
      );
      let body = Node::create(ROOT, &Component::Column(stack(Space::Sm, Align::Stretch)))?;
      root.insert(&body, None);
      let footer = Node::create(ROOT, &Component::Row(stack(Space::Sm, Align::End)))?;
      footer.insert(&button(CLOSE, "Close", ButtonStyle::Primary, false)?, None);
      STATE.with_borrow_mut(|state| {
         state.all = all;
         state.body = Some(body);
      });
      fill("")?;
      open_dialog(
         &Dialog {
            title:    "Draft Navigator".to_owned(),
            subtitle: None,
            size:     DialogSize::Medium,
         },
         &root,
         Some(&footer),
      )
   })();
   match opened {
      Ok(dialog) => STATE.with_borrow_mut(|state| state.dialog = Some(dialog)),
      Err(err) => {
         close();
         toast(&format!("Draft Navigator: could not open ({})", err.name()));
      },
   }
}

fn close() {
   STATE.with_borrow_mut(|state| {
      state.dialog = None;
      state.parts.clear();
      state.body = None;
      state.all.clear();
      state.shown.clear();
   });
}

fn chat_button() -> Result<Mounted, UiError> {
   let node = Node::create(OPEN, &Component::Button(Button {
      label:    "Draft Navigator".to_owned(),
      icon:     Some(Icon::Mana("Pencil".to_owned())),
      style:    ButtonStyle::Ghost,
      active:   false,
      disabled: false,
   }))?;
   mount(Slot::ComposerActions.name(), &node)
}

struct DraftNavigator;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [gateway],
   enabled: false,
   description: "Search unsent drafts, preview their text, and jump to the channel.",
   version: "0.1.0",
   author: "HaloCord (from Equicord's DraftNavigator by rot)",
)]
impl Plugin for DraftNavigator {
   async fn init() -> Result<(), String> {
      let button = chat_button().map_err(|err| format!("chat bar button: {}", err.name()))?;
      let command = declare(0, "drafts", "Open Draft Navigator", None, &[]).map_err(|err| format!("/drafts: {err:?}"))?;
      STATE.with_borrow_mut(|state| {
         state.button = Some(button);
         state.command = Some(command);
      });
      Ok(())
   }

   async fn command_with(_tag: u32, _arguments: Vec<Argument>, _place: Place) -> Outcome {
      show().await;
      Outcome::None
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      match (tag, event) {
         (OPEN, Event::Press) => show().await,
         (SEARCH, Event::Input(query)) => {
            if let Err(err) = fill(&query) {
               write(Level::Warn, &format!("Draft Navigator: search failed ({})", err.name()));
            }
         },
         (ROOT, Event::Dismissed) | (CLOSE, Event::Press) => close(),
         (at, Event::Press) if at >= JUMP => {
            let Some(entry) = STATE.with_borrow(|state| state.shown.get((at - JUMP) as usize).cloned()) else {
               return;
            };
            if navigate(entry.guild, entry.draft.channel, None).is_ok() {
               close();
            } else {
               toast("Draft Navigator: could not open that channel");
            }
         },
         _ => {},
      }
   }
}
