mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::{
   commands_handler::Outcome,
   ui_handler::Event,
};
use sunbird::plugin::{
   commands::{
      Command,
      register,
   },
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   json::Value,
   log::{
      Level,
      write,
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

/// Where the button goes.
#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Spot {
   #[choice(value = "header", label = "Title bar, by the window buttons")]
   Header,
   #[choice(value = "account", label = "Account panel, by mute and deafen")]
   Account,
   #[choice(value = "none", label = "No button, /opendm only")]
   None,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "button", title = "Button", description = "Where the Open a DM button goes", default = Spot::Header)]
   button:  Spot,
   #[setting(key = "command", title = "Add /opendm", description = "Open a DM by typing /opendm and a user ID", default = true)]
   command: bool,
}

const BUTTON: u32 = 1;
const COMMAND: u32 = 2;
const ROOT: u32 = 3;
const FIELD: u32 = 4;
const OPEN: u32 = 5;
const CANCEL: u32 = 6;

const ICON: &str = concat!(
   r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
   r#"<path d="M21 12a8 8 0 0 1-11.6 7.1L4 20l1-4.6A8 8 0 1 1 21 12Z"/><path d="M12 8v8M8 12h8"/></svg>"#
);

#[derive(Default)]
struct State {
   button:  Option<Mounted>,
   command: Option<Command>,
   dialog:  Option<Mounted>,
   typed:   String,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

/// A header button goes in the title bar, or the channel header on a Sunbird without that row.
fn attach(slot: Slot, node: &Node) -> Result<Mounted, sunbird::plugin::ui::UiError> {
   if matches!(slot, Slot::HeaderActions) && let Ok(mounted) = mount("title-bar", node) {
      return Ok(mounted);
   }
   mount(slot.name(), node)
}

fn button(spot: Spot) -> Option<Mounted> {
   let slot = match spot {
      Spot::Header => Slot::HeaderActions,
      Spot::Account => Slot::AccountActions,
      Spot::None => return None,
   };
   Node::create(BUTTON, &Component::Button(Button {
      label:    "Open a DM".to_owned(),
      icon:     Some(if matches!(slot, Slot::HeaderActions) {
         // The header bar draws only Discord's own icons.
         Icon::Mana("ChatPlus".to_owned())
      } else {
         Icon::Svg(ICON.to_owned())
      }),
      style:    ButtonStyle::Icon,
      active:   false,
      disabled: false,
   }))
   .and_then(|node| attach(slot, &node))
   .inspect_err(|err| write(Level::Info, &format!("hc-direct-message-opener: no button: {}", err.name())))
   .ok()
}

fn command(wanted: bool) -> Option<Command> {
   if !wanted {
      return None;
   }
   register(COMMAND, "opendm", "Open a DM with a user ID", None)
      .inspect_err(|err| write(Level::Info, &format!("hc-direct-message-opener: no /opendm: {err:?}")))
      .ok()
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack { gap, align, wrap: false }
}

fn footer_button(tag: u32, label: &str, style: ButtonStyle) -> Result<Node, UiError> {
   Node::create(tag, &Component::Button(Button {
      label: label.to_owned(),
      icon: None,
      style,
      active: false,
      disabled: false,
   }))
}

fn ask() {
   let built = (|| {
      let root = Node::create(ROOT, &Component::Column(stack(Space::Sm, Align::Stretch)))?;
      root.insert(
         &Node::create(ROOT, &Component::Text(Text {
            value: "Paste a user ID or a mention. Turn on Developer Mode in Discord to copy IDs.".to_owned(),
            style: TextStyle::Muted,
            color: None,
         }))?,
         None,
      );
      root.insert(
         &Node::create(FIELD, &Component::Input(Input {
            initial:     String::new(),
            placeholder: "User ID".to_owned(),
            style:       InputStyle::Plain,
            multiline:   false,
         }))?,
         None,
      );
      let footer = Node::create(ROOT, &Component::Row(stack(Space::Sm, Align::End)))?;
      footer.insert(&footer_button(CANCEL, "Cancel", ButtonStyle::Secondary)?, None);
      footer.insert(&footer_button(OPEN, "Open DM", ButtonStyle::Primary)?, None);
      open_dialog(
         &Dialog {
            title:    "Open a DM".to_owned(),
            subtitle: None,
            size:     DialogSize::Small,
         },
         &root,
         Some(&footer),
      )
   })();
   match built {
      Ok(dialog) => STATE.with_borrow_mut(|state| {
         state.dialog = Some(dialog);
         state.typed.clear();
      }),
      Err(err) => toast(&format!("Direct Message Opener: could not open the box ({}).", err.name())),
   }
}

/// Opens the DM with `user`, or says why it could not.
async fn open(user: u64) -> Result<(), String> {
   let reply = send(Write {
      method: WriteMethod::Post,
      path:   "/users/@me/channels".to_owned(),
      body:   Some(logic::open_body(user)),
   })
   .await
   .map_err(|err| format!("{err:?}"))?;
   if reply.status >= 300 {
      return Err(match reply.status {
         400 | 404 => "Discord doesn't know that user".to_owned(),
         403 => "Discord won't open a DM with that user".to_owned(),
         status => format!("Discord said {status}"),
      });
   }
   let channel = Value::parse(&reply.body)
      .and_then(|value| value.get("id"))
      .and_then(|id| id.unsigned().or_else(|| id.text()?.parse().ok()))
      .ok_or("Discord sent no channel")?;
   navigate(None, channel, None).map_err(|err| format!("could not show it ({})", err.name()))
}

/// Opens the DM for `text`, and says what went wrong when it can't.
async fn open_typed(text: &str) -> Option<String> {
   let Some(user) = logic::user_id(text) else {
      return Some("That is not a user ID.".to_owned());
   };
   open(user).await.err().map(|err| format!("Could not open the DM: {err}."))
}

struct DirectMessageOpener;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   description: "Opens a DM with anyone from their user ID, from a button or /opendm",
   version: "0.1.2",
   author: "DavidHiFi",
)]
impl Plugin for DirectMessageOpener {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      STATE.with_borrow_mut(|state| {
         state.button = button(options.button);
         state.command = command(options.command);
      });
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      STATE.with_borrow_mut(|state| match key {
         OptionsKey::Button => {
            state.button = None;
            state.button = button(options.button);
         },
         OptionsKey::Command => {
            state.command = None;
            state.command = command(options.command);
         },
      });
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      match (tag, event) {
         (BUTTON, Event::Press) => ask(),
         (FIELD, Event::Input(text)) => STATE.with_borrow_mut(|state| state.typed = text),
         (FIELD, Event::Submit(text)) => {
            STATE.with_borrow_mut(|state| state.typed = text);
            submit().await;
         },
         (OPEN, Event::Press) => submit().await,
         (CANCEL, Event::Press) | (ROOT, Event::Dismissed) => STATE.with_borrow_mut(|state| state.dialog = None),
         _ => {},
      }
   }

   async fn command(_tag: u32, args: String, _place: Place) -> Outcome {
      if args.trim().is_empty() {
         ask();
         return Outcome::None;
      }
      open_typed(&args).await.map_or(Outcome::None, Outcome::Reply)
   }
}

async fn submit() {
   let typed = STATE.with_borrow(|state| state.typed.clone());
   match open_typed(&typed).await {
      Some(problem) => toast(&problem),
      None => STATE.with_borrow_mut(|state| state.dialog = None),
   }
}
