mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::{
   messages_handler::Verdict,
   ui_handler::Event as UiEvent,
};
use sunbird::plugin::{
   host::{
      local_offset,
      now,
   },
   log::{
      Level,
      write,
   },
   messages::{
      SendHook,
      hook_send,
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
      Select,
      SelectEntry,
      Space,
      Stack,
      Text,
      TextStyle,
      UiError,
      insert_composer,
      mount,
      open_dialog,
      toast,
   },
};
use sunbird_sdk::Slot;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "replaceMessageContents",
      title = "Replace timestamps in message contents",
      description = "A time in backticks, like `13:37` or `1:37pm`, is sent as a Discord timestamp for the next time the clock shows it",
      default = true
   )]
   replace: bool,
}

const ROOT: u32 = 0;
const OPEN: u32 = 1;
const DATE: u32 = 2;
const FORMAT: u32 = 3;
const INSERT: u32 = 4;
const CLOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M19 3h-1V1h-2v2H8V1H6v2H5c-1.11 0-1.99.9-1.99 2L3 19a2 2 0 0 0 2 2h14c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm0 16H5V8h14v11zM7 10h5v5H7v-5z"/></svg>"#;

/// The open picker.
struct Picker {
   _dialog: Mounted,
   select:  Node,
   preview: Node,
   /// The moment picked, in seconds, or none while the typed date can't be read.
   at:      Option<i64>,
   format:  String,
}

thread_local! {
   static SEND: RefCell<Option<SendHook>> = const { RefCell::new(None) };
   static BUTTON: RefCell<Option<Mounted>> = const { RefCell::new(None) };
   static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

fn offset(at: i64) -> i64 {
   u64::try_from(at).ok().and_then(|at| local_offset(at * 1_000)).map_or(0, i64::from)
}

/// The moment a local wall clock time stands for, read through the offset at that time so a
/// daylight saving change in between is counted.
fn utc(local: i64) -> i64 {
   local - offset(local - offset(local))
}

fn now_seconds() -> i64 {
   i64::try_from(now() / 1_000).unwrap_or(0)
}

/// The next moment it is `minutes` past local midnight, today or tomorrow.
fn next(minutes: u64) -> Option<u64> {
   let now = now_seconds();
   let local = now + offset(now);
   let today = local - local.rem_euclid(86_400) + i64::try_from(minutes).ok()? * 60;
   let at = utc(today);
   u64::try_from(if at > now { at } else { utc(today + 86_400) }).ok()
}

fn formats(at: i64, picked: &str) -> Select {
   let (local, away) = (at + offset(at), at - now_seconds());
   Select {
      entries:  logic::FORMATS
         .iter()
         .map(|format| SelectEntry { value: (*format).to_owned(), label: logic::shown(local, away, format) })
         .collect(),
      selected: Some(picked.to_owned()),
   }
}

fn text(value: &str, style: TextStyle) -> Component {
   Component::Text(Text { value: value.to_owned(), style, color: None })
}

fn preview(at: Option<i64>, format: &str) -> Component {
   let value = at.map_or_else(
      || "Type a date like 2026-12-18 13:37".to_owned(),
      |at| format!("{}   {}", logic::shown(at + offset(at), at - now_seconds(), format), logic::tag(at, format)),
   );
   text(&value, TextStyle::Body)
}

fn open() -> Result<(), UiError> {
   let at = now_seconds();
   let stack = || Stack { gap: Space::Sm, align: Align::Stretch, wrap: false };
   let root = Node::create(ROOT, &Component::Column(stack()))?;
   let date = Node::create(DATE, &Component::Input(Input {
      initial:     logic::picked(at + offset(at)),
      placeholder: "2026-12-18 13:37".to_owned(),
      style:       InputStyle::Plain,
      multiline:   false,
   }))?;
   let select = Node::create_select(FORMAT, &formats(at, ""))?;
   let shown = Node::create(ROOT, &preview(Some(at), ""))?;
   root.insert(&Node::create(ROOT, &text("Date and time", TextStyle::Label))?, None);
   root.insert(&date, None);
   root.insert(&Node::create(ROOT, &text("Timestamp Format", TextStyle::Label))?, None);
   root.insert(&select, None);
   root.insert(&Node::create(ROOT, &text("Preview", TextStyle::Label))?, None);
   root.insert(&shown, None);
   let footer = Node::create(ROOT, &Component::Row(Stack { gap: Space::Sm, align: Align::End, wrap: false }))?;
   footer.insert(
      &Node::create(INSERT, &Component::Button(Button {
         label:    "Insert".to_owned(),
         icon:     None,
         style:    ButtonStyle::Primary,
         active:   false,
         disabled: false,
      }))?,
      None,
   );
   let dialog = open_dialog(
      &Dialog { title: "Timestamp Picker".to_owned(), subtitle: None, size: DialogSize::Small },
      &root,
      Some(&footer),
   )?;
   PICKER.set(Some(Picker { _dialog: dialog, select, preview: shown, at: Some(at), format: String::new() }));
   Ok(())
}

fn insert() {
   let Some((at, format)) = PICKER.with_borrow(|picker| picker.as_ref().map(|picker| (picker.at, picker.format.clone()))) else {
      return;
   };
   let Some(at) = at else {
      toast("Type a date like 2026-12-18 13:37 first");
      return;
   };
   PICKER.set(None);
   if let Err(err) = insert_composer(&format!("{} ", logic::tag(at, &format))) {
      toast(&format!("Could not type the timestamp: {}", err.name()));
   }
}

struct SendTimestamps;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [messages],
   description: "Sends a time in backticks, like `13:37` or `1:37pm`, as a Discord timestamp, and adds a button with a date picker to the message box",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for SendTimestamps {
   async fn init() -> Result<(), String> {
      SEND.set(Options::load().replace.then(|| hook_send(0)));
      let button = Component::Button(Button {
         label:    "Insert Timestamp".to_owned(),
         icon:     Some(Icon::Svg(CLOCK.to_owned())),
         style:    ButtonStyle::Icon,
         active:   false,
         disabled: false,
      });
      match Node::create(OPEN, &button).and_then(|node| mount(Slot::ComposerActions.name(), &node)) {
         Ok(mounted) => BUTTON.set(Some(mounted)),
         Err(err) => write(Level::Info, &format!("hc-send-timestamps: no message box button: {}", err.name())),
      }
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, settings: Options) {
      SEND.set(settings.replace.then(|| hook_send(0)));
   }

   fn send(_tag: u32, text: String, _place: Place) -> Verdict {
      logic::stamp(&text, next).map_or(Verdict::Keep, Verdict::Replace)
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      match (tag, event) {
         (OPEN, UiEvent::Press) => {
            if let Err(err) = open() {
               toast(&format!("Could not open the timestamp picker: {}", err.name()));
            }
         },
         (INSERT, UiEvent::Press) => insert(),
         (ROOT, UiEvent::Dismissed) => PICKER.set(None),
         (DATE, UiEvent::Input(text)) => PICKER.with_borrow_mut(|picker| {
            if let Some(picker) = picker {
               picker.at = logic::typed(&text).map(utc);
               if let Some(at) = picker.at {
                  let _ = picker.select.update_select(&formats(at, &picker.format));
               }
               let _ = picker.preview.update(&preview(picker.at, &picker.format));
            }
         }),
         (FORMAT, UiEvent::Input(format)) => PICKER.with_borrow_mut(|picker| {
            if let Some(picker) = picker {
               picker.format = format;
               let _ = picker.preview.update(&preview(picker.at, &picker.format));
               if let Some(at) = picker.at {
                  let _ = picker.select.update_select(&formats(at, &picker.format));
               }
            }
         }),
         _ => {},
      }
   }
}
