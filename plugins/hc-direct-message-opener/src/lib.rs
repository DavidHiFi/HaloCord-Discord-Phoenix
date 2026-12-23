mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
   discord_write::{Write, WriteMethod, send},
   host::current_user,
   json::Value,
   types::{Icon, Place},
   ui::{
      Align, Button, ButtonStyle, Component, Dialog, DialogSize, Input, InputStyle, Mounted, Node,
      Space, Stack, UiError, mount, navigate, open_dialog, toast,
   },
};
use sunbird_sdk::Slot;
use exports::sunbird::plugin::commands_handler::Outcome;
use sunbird::plugin::commands::{Command, Parameter, ParameterKind, declare};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Location {
   #[choice(value = "header", label = "Title bar")]
   Header,
   #[choice(value = "account", label = "Account panel")]
   Account,
   #[choice(value = "none", label = "No button")]
   None,
}


const HEADER: u32 = 1;
const FORM: u32 = 2;
const FIELD: u32 = 3;
const OPEN: u32 = 4;
const CANCEL: u32 = 5;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "button", title = "Button", description = "Where to show Open DM", default = Location::Header)]
   button: Location,
   #[setting(key = "command", title = "Add /opendm", description = "Open a DM using a user ID or mention", default = true)]
   command: bool,
}

#[derive(Default)]
struct State {
   command: Option<Command>,
   header: Option<(Node, Mounted)>,
   dialog: Option<Mounted>,
   typed: String,
   opening: bool,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn button(tag: u32, label: &str, style: ButtonStyle, icon: Option<Icon>) -> Result<Node, UiError> {
   Node::create(
      tag,
      &Component::Button(Button {
         label: label.into(),
         icon,
         style,
         active: false,
         disabled: false,
      }),
   )
}

fn update_header(location: Location) -> Result<(), UiError> {
   STATE.with_borrow_mut(|state| state.header = None);
   if location != Location::None {
      let button = button(
         HEADER,
         "Open DM by User ID",
         ButtonStyle::Icon,
         Some(Icon::Mana("Chat".into())),
      )?;
      let mounted = if location == Location::Account {
         mount(Slot::AccountActions.name(), &button)?
      } else {
         mount("title-bar", &button).or_else(|_| mount(Slot::HeaderActions.name(), &button))?
      };
      STATE.with_borrow_mut(|state| state.header = Some((button, mounted)));
   }
   Ok(())
}

fn dialog() -> Result<Mounted, UiError> {
   let root = Node::create(
      FIELD,
      &Component::Input(Input {
         initial: String::new(),
         placeholder: "Discord user ID".to_owned(),
         style: InputStyle::Plain,
         multiline: false,
      }),
   )?;
   let footer = Node::create(
      FORM,
      &Component::Row(Stack {
         gap: Space::Sm,
         align: Align::End,
         wrap: false,
      }),
   )?;
   footer.insert(
      &button(CANCEL, "Cancel", ButtonStyle::Secondary, None)?,
      None,
   );
   footer.insert(&button(OPEN, "Open DM", ButtonStyle::Primary, None)?, None);
   open_dialog(
      &Dialog {
         title: "Open Direct Message".into(),
         subtitle: Some("Enter the Discord user ID or paste a user mention.".into()),
         size: DialogSize::Small,
      },
      &root,
      Some(&footer),
   )
}

async fn open_dm(user: u64) -> Result<(), String> {
   let response = send(Write {
      method: WriteMethod::Post,
      path: "/users/@me/channels".into(),
      body: Some(logic::recipient_body(user)),
   })
   .await
   .map_err(|error| format!("Could not open the DM ({}).", error.name()))?;
   if !(200..300).contains(&response.status) {
      return Err(format!(
         "Discord could not open the DM (HTTP {}).",
         response.status
      ));
   }
   let channel = Value::parse(&response.body)
      .and_then(|value| value.get("id"))
      .and_then(|id| id.unsigned().or_else(|| id.text()?.parse().ok()))
      .filter(|id| *id > 0)
      .ok_or("Discord returned no DM channel.")?;
   navigate(None, channel, None)
      .map_err(|error| format!("Could not navigate to the DM ({}).", error.name()))
}

async fn submit() {
   let Some(text) = STATE
      .with_borrow(|state| (state.dialog.is_some() && !state.opening).then(|| state.typed.clone()))
   else {
      return;
   };
   let Some(user) = logic::user_id(&text) else {
      toast("Enter a valid Discord user ID.");
      return;
   };
   if Some(user) == current_user() {
      toast("Enter someone else's Discord user ID.");
      return;
   }
   STATE.with_borrow_mut(|state| state.opening = true);
   let result = open_dm(user).await;
   STATE.with_borrow_mut(|state| state.opening = false);
   match result {
      Ok(()) => close_dialog(),
      Err(error) => toast(&error),
   }
}

fn close_dialog() {
   STATE.with_borrow_mut(|state| {
      state.dialog = None;
      state.typed.clear();
   });
}

fn sync_command(enabled: bool) {
   STATE.with_borrow_mut(|s| s.command = None);
   if !enabled { return; }
   let parameter = Parameter {
      name: "user".into(), description: "User ID or mention".into(),
      kind: ParameterKind::Text, required: true,
   };
   match declare(6, "opendm", "Open a direct message", None, &[parameter]) {
      Ok(cmd) => STATE.with_borrow_mut(|s| s.command = Some(cmd)),
      Err(err) => toast(&format!("Could not add /opendm ({err:?})")),
   }
}

struct DirectMessageOpener;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   enabled: false,
   warning: "Opens a DM as you when you submit a user ID",
   description: "Open a DM by ID or mention with a button or /opendm",
   version: "0.1.4",
   author: "HaloCord (from x2b)",
)]
impl Plugin for DirectMessageOpener {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      sync_command(options.command);
      update_header(options.button).map_err(|err| err.name().to_owned())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      if matches!(_key, OptionsKey::Command) {
         sync_command(options.command);
         return;
      }
      if let Err(err) = update_header(options.button) {
         toast(&format!(
            "Could not update the Open DM button ({}).",
            err.name()
         ));
      }
   }

   async fn command(_tag: u32, args: String, _place: Place) -> Outcome {
      let Some(user) = logic::user_id(&args) else { return Outcome::Reply("Enter a valid user ID or mention.".into()); };
      if current_user() == Some(user) { return Outcome::Reply("Choose someone else.".into()); }
      match open_dm(user).await {
         Ok(()) => Outcome::None,
         Err(error) => Outcome::Reply(error),
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      match (tag, event) {
         (HEADER, Event::Press)
            if STATE.with_borrow(|state| state.dialog.is_none() && !state.opening) =>
         {
            match dialog() {
               Ok(dialog) => STATE.with_borrow_mut(|state| state.dialog = Some(dialog)),
               Err(err) => toast(&format!(
                  "Could not show the Open DM dialog ({}).",
                  err.name()
               )),
            }
         }
         (FIELD, Event::Input(text)) => STATE.with_borrow_mut(|state| state.typed = text),
         (FIELD, Event::Submit(text)) => {
            STATE.with_borrow_mut(|state| state.typed = text);
            submit().await;
         }
         (OPEN, Event::Press) => submit().await,
         (CANCEL, Event::Press) | (_, Event::Dismissed) => close_dialog(),
         _ => {}
      }
   }
}
