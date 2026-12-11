mod logic;

use std::{
   cell::RefCell,
   collections::BTreeMap,
};

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
   commands::{
      Argument,
      Command,
      Outcome,
      Parameter,
      ParameterKind,
      Value,
      declare,
   },
   discord::get,
   json::Value as Json,
   log::{
      Level,
      write,
   },
   storage,
   types::{
      Icon,
      Place,
   },
   ui::{
      Action,
      Align,
      Button,
      ButtonStyle,
      Choice,
      Component,
      Decorator,
      Glyph,
      GlyphArt,
      Input,
      InputStyle,
      MenuAction,
      MenuTarget,
      Mounted,
      Node,
      Piece,
      Rendered,
      Space,
      Stack,
      Text,
      TextStyle,
      add_menu_action,
      copy,
      decorate,
      open_page,
      toast,
   },
};
use sunbird_sdk::Decoration;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "menu",
      title = "Notes in the right-click menu",
      description = "Add Notes to a person's right-click menu",
      default = true
   )]
   menu:       bool,
   #[setting(
      key = "marker",
      title = "Mark people with notes",
      description = "Show a small note icon after the names of people you wrote a note about",
      default = true
   )]
   marker:     bool,
   #[setting(
      key = "saveOnClose",
      title = "Save when the page closes",
      description = "Keep what you typed when you close the notes page without pressing Save",
      default = true
   )]
   save_close: bool,
   #[setting(
      key = "importOverwrite",
      title = "Import replaces notes",
      description = "Let /importnotes replace a note you already wrote here",
      default = false
   )]
   overwrite:  bool,
}

const ROOT: u32 = 0;
const INPUT: u32 = 1;
const SAVE: u32 = 2;
const DELETE: u32 = 3;
const COPY: u32 = 4;
const MARK: u32 = 5;

const NOTE: u32 = 10;
const NOTES: u32 = 11;
const DROP: u32 = 12;
const IMPORT: u32 = 13;

const KEY: &str = "notes";
/// The longest reply Discord shows in one message.
const LIMIT: usize = 1990;
const PENCIL: &str = concat!(
   r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">"#,
   r#"<path d="M5 3h10l4 4v14H5zM8 11h8v1.6H8zm0 3.4h8V16H8zm0-6.8h5v1.6H8z"/></svg>"#,
);

struct Page {
   _mounted: Mounted,
   input:    Node,
   user:     u64,
   draft:    String,
}

#[derive(Default)]
struct State {
   notes:    BTreeMap<u64, String>,
   rows:     Vec<Action>,
   decor:    Option<Decorator>,
   commands: Vec<Command>,
   page:     Option<Page>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn load() -> BTreeMap<u64, String> {
   let Some(saved) = storage::get(KEY).and_then(|text| Json::parse(&text)) else {
      return BTreeMap::new();
   };
   saved
      .entries()
      .into_iter()
      .filter_map(|(id, note)| Some((id.parse().ok()?, note.text()?)))
      .filter(|(_, note): &(u64, String)| !note.trim().is_empty())
      .collect()
}

fn save() {
   let text = STATE.with_borrow(|state| logic::encode(&state.notes));
   if let Err(err) = storage::set(KEY, &text) {
      toast(&format!("User Notes: saving failed ({})", err.name()));
   }
   STATE.with_borrow(|state| {
      if let Some(decor) = &state.decor {
         decor.invalidate(None);
      }
   });
}

fn set_note(user: u64, note: &str) {
   let note = note.trim();
   STATE.with_borrow_mut(|state| {
      if note.is_empty() {
         state.notes.remove(&user);
      } else {
         state.notes.insert(user, note.to_owned());
      }
   });
   save();
}

fn ui_error(err: impl std::fmt::Debug) -> String {
   format!("{err:?}")
}

fn hooks(options: &Options) -> Result<(), String> {
   let mut rows = Vec::new();
   if options.menu {
      let row = MenuAction {
         row:         Choice {
            label:  "Notes".to_owned(),
            icon:   Some(Icon::Svg(PENCIL.to_owned())),
            danger: false,
         },
         priority:    0,
         conditional: false,
         children:    Vec::new(),
      };
      rows.push(add_menu_action(ROOT, MenuTarget::User, &row).map_err(ui_error)?);
   }
   let decor = if options.marker {
      Some(decorate(MARK, Decoration::AuthorName.name(), 2).map_err(ui_error)?)
   } else {
      None
   };
   STATE.with_borrow_mut(|state| {
      state.rows = rows;
      state.decor = decor;
   });
   Ok(())
}

fn button(label: &str, tag: u32, style: ButtonStyle) -> Result<Node, String> {
   let button =
      Button { label: label.to_owned(), icon: None, style, active: false, disabled: false };
   Node::create(tag, &Component::Button(button)).map_err(ui_error)
}

fn show(user: u64, name: &str) -> Result<(), String> {
   let draft = STATE.with_borrow(|state| state.notes.get(&user).cloned().unwrap_or_default());
   let column = Stack { gap: Space::Md, align: Align::Stretch, wrap: false };
   let root = Node::create(ROOT, &Component::Column(column)).map_err(ui_error)?;
   let hint = Text {
      value: "Only you can see these notes. They stay on this computer.".to_owned(),
      style: TextStyle::Muted,
      color: None,
   };
   root.insert(&Node::create(ROOT, &Component::Text(hint)).map_err(ui_error)?, None);
   let input = Input {
      initial:     draft.clone(),
      placeholder: "Write a note".to_owned(),
      style:       InputStyle::Plain,
      multiline:   true,
   };
   let input = Node::create(INPUT, &Component::Input(input)).map_err(ui_error)?;
   root.insert(&input, None);
   let row = Stack { gap: Space::Sm, align: Align::Center, wrap: true };
   let actions = Node::create(ROOT, &Component::Row(row)).map_err(ui_error)?;
   actions.insert(&button("Save", SAVE, ButtonStyle::Primary)?, None);
   actions.insert(&button("Copy", COPY, ButtonStyle::Secondary)?, None);
   actions.insert(&button("Delete note", DELETE, ButtonStyle::Danger)?, None);
   root.insert(&actions, None);
   let mounted = open_page(&format!("Notes: {name}"), &root).map_err(ui_error)?;
   STATE.with_borrow_mut(|state| {
      state.page = Some(Page { _mounted: mounted, input, user, draft });
   });
   Ok(())
}

async fn name_of(user: u64) -> String {
   let Ok(response) = get(format!("/users/{user}")).await else {
      return user.to_string();
   };
   Json::parse(&response.body)
      .and_then(|found| {
         ["global_name", "username"].iter().find_map(|key| found.get(key)?.text())
      })
      .filter(|name| !name.is_empty())
      .unwrap_or_else(|| user.to_string())
}

async fn import() -> String {
   let response = match get("/users/@me/notes".to_owned()).await {
      Ok(response) if response.status == 200 => response,
      Ok(response) => return format!("Discord said {} when asked for its notes.", response.status),
      Err(err) => return format!("Could not reach Discord ({}).", err.name()),
   };
   let Some(found) = Json::parse(&response.body) else {
      return "Discord sent something that is not JSON.".to_owned();
   };
   let found: Vec<(u64, String)> = found
      .entries()
      .into_iter()
      .filter_map(|(id, note)| Some((id.parse().ok()?, note.text()?)))
      .collect();
   let total = found.len();
   let overwrite = Options::load().overwrite;
   let changed = STATE.with_borrow_mut(|state| logic::merge(&mut state.notes, found, overwrite));
   save();
   format!("Discord had {total} notes. Added or changed {changed}.")
}

fn parameter(name: &str, description: &str, kind: ParameterKind, required: bool) -> Parameter {
   Parameter { name: name.to_owned(), description: description.to_owned(), kind, required }
}

async fn run(tag: u32, arguments: Vec<Argument>) -> String {
   let (mut user, mut text) = (None, None);
   for argument in arguments {
      match (argument.name.as_str(), argument.value) {
         ("user", Value::User(id)) => user = Some(id),
         ("text" | "search", Value::Text(value)) => text = Some(value),
         _ => {},
      }
   }
   match (tag, user) {
      (NOTE, Some(user)) => match text {
         Some(text) if !text.trim().is_empty() => {
            set_note(user, &text);
            format!("Saved your note on <@{user}>.")
         },
         _ => STATE.with_borrow(|state| match state.notes.get(&user) {
            Some(note) => format!("<@{user}>: {note}"),
            None => format!("No note on <@{user}> yet."),
         }),
      },
      (DROP, Some(user)) => {
         let had = STATE.with_borrow(|state| state.notes.contains_key(&user));
         set_note(user, "");
         if had {
            format!("Deleted your note on <@{user}>.")
         } else {
            "No note to delete.".to_owned()
         }
      },
      (NOTES, _) => STATE.with_borrow(|state| {
         let found = logic::find(&state.notes, text.as_deref().unwrap_or(""));
         if found.is_empty() {
            "No notes match.".to_owned()
         } else {
            logic::listing(&found, LIMIT)
         }
      }),
      (IMPORT, _) => import().await,
      _ => "Pick someone.".to_owned(),
   }
}

struct UserNotes;

#[sunbird_sdk::plugin(
   name: "User Notes",
   platform: "desktop",
   settings: Options,
   grants: [discord_read],
   description: "Notes on people with no limit, from their right-click menu or /note",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for UserNotes {
   async fn init() -> Result<(), String> {
      let notes = load();
      let user = |what: &str| parameter("user", what, ParameterKind::User, true);
      let commands = vec![
         declare(NOTE, "note", "Show or write your note on someone", None, &[
            user("Who the note is about"),
            parameter("text", "The new note; leave out to show it", ParameterKind::Text, false),
         ]),
         declare(NOTES, "notes", "List or search your notes", None, &[parameter(
            "search",
            "Words to look for",
            ParameterKind::Text,
            false,
         )]),
         declare(DROP, "deletenote", "Delete your note on someone", None, &[user(
            "Whose note to delete",
         )]),
         declare(IMPORT, "importnotes", "Copy your Discord notes in here", None, &[]),
      ]
      .into_iter()
      .collect::<Result<Vec<_>, _>>()
      .map_err(ui_error)?;
      STATE.with_borrow_mut(|state| {
         state.notes = notes;
         state.commands = commands;
      });
      hooks(&Options::load())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      STATE.with_borrow_mut(|state| {
         state.rows.clear();
         state.decor = None;
      });
      if let Err(err) = hooks(&options) {
         write(Level::Warn, &format!("user-notes: {err}"));
      }
   }

   async fn command_with(tag: u32, arguments: Vec<Argument>, _place: Place) -> Outcome {
      Outcome::Reply(run(tag, arguments).await)
   }

   async fn menu_action(_tag: u32, _child: Option<u32>, _target: MenuTarget, id: u64) {
      let name = name_of(id).await;
      if let Err(err) = show(id, &name) {
         toast(&format!("User Notes: {err}"));
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      match (tag, event) {
         (INPUT, Event::Input(text) | Event::Submit(text)) => STATE.with_borrow_mut(|state| {
            if let Some(page) = state.page.as_mut() {
               page.draft = text;
            }
         }),
         (ROOT, Event::Dismissed) => {
            let page = STATE.with_borrow_mut(|state| state.page.take());
            if let Some(page) = page
               && Options::load().save_close
            {
               set_note(page.user, &page.draft);
            }
         },
         (SAVE, Event::Press) => {
            let draft = STATE.with_borrow(|state| {
               state.page.as_ref().map(|page| (page.user, page.draft.clone()))
            });
            if let Some((user, draft)) = draft {
               set_note(user, &draft);
               toast("Note saved");
            }
         },
         (COPY, Event::Press) => STATE.with_borrow(|state| {
            if let Some(page) = &state.page {
               copy(&page.draft);
               toast("Copied the note");
            }
         }),
         (DELETE, Event::Press) => {
            let user = STATE.with_borrow_mut(|state| {
               let page = state.page.as_mut()?;
               page.draft.clear();
               page.input.set_input("");
               Some(page.user)
            });
            if let Some(user) = user {
               set_note(user, "");
               toast("Note deleted");
            }
         },
         _ => {},
      }
   }

   fn render(_tag: u32, id: u64) -> Option<Rendered> {
      if !STATE.with_borrow(|state| state.notes.contains_key(&id)) {
         return None;
      }
      let glyph = Glyph {
         art:   GlyphArt::Svg(PENCIL.to_owned()),
         color: Some(0xFF94_9BA4),
         uri:   None,
      };
      Some(Rendered {
         pieces: vec![Piece { text: String::new(), color: None, icons: vec![glyph] }],
         tint:   None,
      })
   }
}
