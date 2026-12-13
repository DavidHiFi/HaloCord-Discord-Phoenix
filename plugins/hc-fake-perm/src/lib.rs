mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::commands_handler::Outcome;
use logic::Hidden;
use sunbird::plugin::{
   commands::{
      Command,
      register,
   },
   entities::Message,
   log::{
      Level,
      write,
   },
   rewrite::{
      LocalOverride,
      hide_message,
      hide_user,
   },
   storage,
   types::Place,
   ui::{
      Action,
      Choice,
      MenuAction,
      MenuTarget,
      MessageAction,
      add_menu_action,
      add_message_action,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "hideMessage",
      title = "Hide this message",
      description = "A row on a message's menu that hides it from your screen only",
      default = true
   )]
   hide_message: bool,
   #[setting(
      key = "hideUser",
      title = "Hide this person",
      description = "A row on a person's menu that hides their messages from your screen only",
      default = true
   )]
   hide_user:    bool,
   #[setting(
      key = "remember",
      title = "Keep hiding after a restart",
      description = "The hidden things stay hidden when Discord starts again",
      default = true
   )]
   remember:     bool,
   #[setting(
      key = "maxHidden",
      title = "At most hidden",
      description = "How many things can be hidden at once, the oldest showing again past it (1 to 4096)",
      default = 256.0
   )]
   max_hidden:   f64,
}

const HIDE_MESSAGE: u32 = 1;
const HIDE_USER: u32 = 2;
const COMMAND: u32 = 3;
const STORAGE: &str = "hidden";
const MOST: f64 = 4096.0;

struct Held {
   _command: Option<Command>,
   _rows:   Vec<Action>,
   /// The keys of what is hidden now, oldest first, with the override keeping each hidden.
   hidden:  Vec<(String, LocalOverride)>,
}

thread_local! {
   static HELD: RefCell<Held> = const { RefCell::new(Held { _command: None, _rows: Vec::new(), hidden: Vec::new() }) };
}

fn most(options: &Options) -> usize {
   options.max_hidden.clamp(1.0, MOST) as usize
}

fn save(options: &Options) {
   if !options.remember {
      storage::delete(STORAGE);
      return;
   }
   let keys: Vec<String> = HELD.with_borrow(|held| held.hidden.iter().map(|(key, _)| key.clone()).collect());
   if let Err(err) = storage::set(STORAGE, &keys.join(",")) {
      write(Level::Warn, &format!("hc-fake-perm: could not keep the hidden list ({err})"));
   }
}

/// Keeps `kept` for `hidden`, dropping the oldest past the cap, which shows it again.
fn keep(hidden: Hidden, kept: LocalOverride) {
   let options = Options::load();
   let mut keys: Vec<String> = HELD.with_borrow(|held| held.hidden.iter().map(|(key, _)| key.clone()).collect());
   let dropped = logic::keep(&mut keys, hidden.key(), most(&options));
   HELD.with_borrow_mut(|held| {
      if let Some(dropped) = &dropped {
         held.hidden.retain(|(key, _)| key != dropped);
      }
      held.hidden.push((hidden.key(), kept));
   });
   save(&options);
}

async fn hide(hidden: Hidden) {
   let done = match hidden {
      Hidden::Message { channel, message } => hide_message(channel, message).await,
      Hidden::User(user) => hide_user(user).await,
   };
   match done {
      Ok(kept) => {
         keep(hidden, kept);
         toast(match hidden {
            Hidden::Message { .. } => "Hidden from your screen",
            Hidden::User(_) => "Their messages are hidden from your screen",
         });
      },
      Err(err) => toast(&format!("Could not hide it: {err}")),
   }
}

/// Shows everything again.
fn clear() {
   HELD.with_borrow_mut(|held| held.hidden.clear());
   storage::delete(STORAGE);
}

/// Hides what a previous run kept hidden.
async fn restore() {
   let Some(list) = storage::get(STORAGE) else {
      return;
   };
   for key in list.split(',').filter_map(Hidden::parse) {
      let done = match key {
         Hidden::Message { channel, message } => hide_message(channel, message).await,
         Hidden::User(user) => hide_user(user).await,
      };
      if let Ok(kept) = done {
         HELD.with_borrow_mut(|held| held.hidden.push((key.key(), kept)));
      }
   }
}

fn place_rows(options: &Options) {
   let mut rows = Vec::new();
   if options.hide_message {
      let row = MessageAction {
         row:         Choice {
            label:  "Hide for me".to_owned(),
            icon:   None,
            danger: false,
         },
         priority:    0,
         conditional: false,
         children:    Vec::new(),
      };
      match add_message_action(HIDE_MESSAGE, &row) {
         Ok(action) => rows.push(action),
         Err(err) => write(Level::Info, &format!("hc-fake-perm: no message row: {}", err.name())),
      }
   }
   if options.hide_user {
      let row = MenuAction {
         row:         Choice {
            label:  "Hide their messages for me".to_owned(),
            icon:   None,
            danger: false,
         },
         priority:    0,
         conditional: false,
         children:    Vec::new(),
      };
      match add_menu_action(HIDE_USER, MenuTarget::User, &row) {
         Ok(action) => rows.push(action),
         Err(err) => write(Level::Info, &format!("hc-fake-perm: no person row: {}", err.name())),
      }
   }
   HELD.with_borrow_mut(|held| held._rows = rows);
}

fn place_command(shown: bool) {
   let command = shown
      .then(|| register(COMMAND, "fakeperm", "Show everything hidden again, or count it", None))
      .transpose()
      .inspect_err(|err| write(Level::Info, &format!("hc-fake-perm: no /fakeperm: {err:?}")))
      .ok()
      .flatten();
   HELD.with_borrow_mut(|held| held._command = command);
}

struct FakePerm;

#[sunbird_sdk::plugin(
   settings: Options,
   grants: [rewrite],
   description: "Hides a message or a person on your screen only, like a moderator would, and keeps it hidden",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for FakePerm {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      place_rows(&options);
      place_command(true);
      restore().await;
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      match key {
         OptionsKey::HideMessage | OptionsKey::HideUser => place_rows(&options),
         OptionsKey::Remember => save(&options),
         _ => {},
      }
   }

   async fn message_action(tag: u32, _child: Option<u32>, message: &Message) {
      if tag != HIDE_MESSAGE {
         return;
      }
      let (Some(channel), Some(id)) = (message.channel(), message.id()) else {
         toast("This message has no id to hide");
         return;
      };
      hide(Hidden::Message { channel, message: id }).await;
   }

   async fn menu_action(tag: u32, _child: Option<u32>, target: MenuTarget, id: u64) {
      if tag == HIDE_USER && matches!(target, MenuTarget::User) {
         hide(Hidden::User(id)).await;
      }
   }

   async fn command(tag: u32, args: String, _place: Place) -> Outcome {
      if tag != COMMAND {
         return Outcome::None;
      }
      match args.trim().to_ascii_lowercase().as_str() {
         "" | "clear" => {
            clear();
            Outcome::Reply("Everything is shown again.".to_owned())
         },
         "count" => {
            let count = HELD.with_borrow(|held| held.hidden.len());
            Outcome::Reply(format!("{count} hidden."))
         },
         other => Outcome::Reply(format!("Unknown \"{other}\": use clear or count.")),
      }
   }
}
