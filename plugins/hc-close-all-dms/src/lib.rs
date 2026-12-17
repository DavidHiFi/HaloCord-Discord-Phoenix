mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event;
use logic::{
   Dm,
   Keep,
   plural,
   toggle_kept,
};
use sunbird::plugin::{
   discord::get,
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   host::sleep,
   json::Value,
   log::{
      Level,
      write,
   },
   settings,
   types::{
      Icon,
      Place,
   },
   ui::{
      Action,
      Button,
      ButtonStyle,
      Choice,
      Component,
      MenuTarget,
      MenuAction,
      Mounted,
      Node,
      Panel,
      PanelButton,
      PanelProgress,
      UserPanel,
      add_menu_action,
      add_user_panel,
      choose,
      mount,
      toast,
   },
};
use sunbird_sdk::Slot;

const STOP: u32 = 1;
const OPEN: u32 = 2;
/// Menu row tags.
const CLOSE_ROW: u32 = 0;
const KEEP_ROW: u32 = 1;

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Zm3.7 12.3a1 1 0 0 1-1.4 1.4L12 13.4l-2.3 2.3a1 1 0 0 1-1.4-1.4l2.3-2.3-2.3-2.3a1 1 0 0 1 1.4-1.4l2.3 2.3 2.3-2.3a1 1 0 0 1 1.4 1.4L13.4 12l2.3 2.3Z"/></svg>"#;

/// Where the Close all DMs button goes, as ChatsScrapper's location setting.
#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Spot {
   #[choice(value = "none", label = "No button, menus only")]
   None,
   #[choice(value = "chatbar", label = "Message box, by the gift and emoji buttons")]
   Chatbar,
   #[choice(value = "header", label = "Channel header, by the inbox")]
   Header,
   #[choice(value = "account", label = "Account panel, by mute and deafen")]
   Account,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "button",
      title = "Button",
      description = "Where the Close all DMs button sits",
      default = Spot::Chatbar
   )]
   button:       Spot,
   #[setting(
      key = "keepRow",
      title = "Keep row on people",
      description = "Add Keep DM open to a person's right-click menu. It puts them on Always keep or takes them off",
      default = true
   )]
   keep_row:     bool,
   #[setting(
      key = "onPeople",
      title = "Row on people",
      description = "Put Close all DMs on the menu you get by right clicking a person",
      default = true
   )]
   on_people:    bool,
   #[setting(
      key = "onServers",
      title = "Row on servers",
      description = "Put Close all DMs on the menu you get by right clicking a server",
      default = true
   )]
   on_servers:   bool,
   #[setting(
      key = "confirm",
      title = "Ask first",
      description = "Say how many DMs will close and wait for a yes",
      default = true
   )]
   confirm:      bool,
   #[setting(
      key = "delayMs",
      title = "Wait between closes (ms)",
      description = "HaloCord waited 50 ms between each one",
      default = 50.0
   )]
   delay_ms:     f64,
   #[setting(
      key = "keepFriends",
      title = "Keep friends' DMs",
      description = "Leave DMs with your friends open",
      default = false
   )]
   keep_friends: bool,
   #[setting(
      key = "keepList",
      title = "Always keep",
      description = "User or DM ids to leave open, separated by commas",
      default = ""
   )]
   keep_list:    String,
}

thread_local! {
   static ROWS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
   static BUTTON: RefCell<Option<Mounted>> = const { RefCell::new(None) };
   static BUSY: Cell<bool> = const { Cell::new(false) };
   static STOPPED: Cell<bool> = const { Cell::new(false) };
}

fn row(tag: u32, target: MenuTarget, label: &str, danger: bool) -> Option<Action> {
   add_menu_action(tag, target, &MenuAction {
      row:         Choice {
         label: label.to_owned(),
         icon: None,
         danger,
      },
      priority:    0,
      conditional: false,
      children:    Vec::new(),
   })
   .inspect_err(|err| write(Level::Info, &format!("hc-close-all-dms: row: {}", err.name())))
   .ok()
}

fn sync_rows(options: &Options) {
   ROWS.set(Vec::new());
   let mut rows = Vec::new();
   if options.on_people {
      rows.extend(row(CLOSE_ROW, MenuTarget::User, "Close all DMs", true));
   }
   if options.on_servers {
      rows.extend(row(CLOSE_ROW, MenuTarget::Guild, "Close all DMs", true));
   }
   if options.keep_row {
      rows.extend(row(KEEP_ROW, MenuTarget::User, "Keep DM open", false));
   }
   ROWS.set(rows);
   sync_button(options.button);
}

fn sync_button(spot: Spot) {
   BUTTON.set(None);
   let slot = match spot {
      Spot::None => return,
      Spot::Chatbar => Slot::ComposerActions,
      Spot::Header => Slot::HeaderActions,
      Spot::Account => Slot::AccountActions,
   };
   let placed = Node::create(OPEN, &Component::Button(Button {
      label:    "Close all DMs".to_owned(),
      icon:     Some(if matches!(slot, Slot::HeaderActions) {
         // The header bar draws only Discord's own icons.
         Icon::Mana("ChatX".to_owned())
      } else {
         Icon::Svg(ICON.to_owned())
      }),
      style:    ButtonStyle::Icon,
      active:   false,
      disabled: false,
   }))
   .and_then(|node| mount(slot.name(), &node))
   .inspect_err(|err| write(Level::Info, &format!("hc-close-all-dms: no button: {}", err.name())))
   .ok();
   BUTTON.set(placed);
}

/// Adds `person` to Always keep, or takes them off it.
fn toggle_keep(person: u64) {
   let (text, kept) = toggle_kept(&Options::load().keep_list, person);
   if !settings::set("keepList", &settings::Value::Text(text)) {
      toast("Couldn't change Always keep");
      return;
   }
   toast(if kept {
      "Kept: Close all DMs leaves this DM open"
   } else {
      "Taken off Always keep"
   });
}

async fn run_close() {
   if BUSY.replace(true) {
      return;
   }
   if let Err(err) = close_all().await {
      write(Level::Warn, &format!("hc-close-all-dms: {err}"));
      toast("Couldn't close DMs");
   }
   BUSY.set(false);
}

async fn list(path: &str) -> Result<Vec<Value>, String> {
   let reply = get(path.to_owned()).await.map_err(|err| format!("{path}: {err:?}"))?;
   if reply.status != 200 {
      return Err(format!("{path}: status {}", reply.status));
   }
   Ok(Value::parse(&reply.body).map(|value| value.items()).unwrap_or_default())
}

fn id(value: &Value, key: &str) -> Option<u64> {
   value.get(key).and_then(|id| id.unsigned())
}

async fn dms() -> Result<Vec<Dm>, String> {
   Ok(list("/users/@me/channels")
      .await?
      .iter()
      .filter_map(|channel| {
         Some(Dm {
            id:     id(channel, "id")?,
            kind:   channel.get("type")?.integer()?,
            people: channel
               .get("recipients")
               .map(|people| people.items().iter().filter_map(|user| id(user, "id")).collect())
               .unwrap_or_default(),
         })
      })
      .collect())
}

async fn friends() -> Result<Vec<u64>, String> {
   Ok(list("/users/@me/relationships")
      .await?
      .iter()
      .filter(|person| person.get("type").and_then(|kind| kind.integer()) == Some(1))
      .filter_map(|person| id(person, "id"))
      .collect())
}

fn panel(done: usize, total: usize) -> Panel {
   #[expect(clippy::cast_precision_loss, reason = "DM counts are small")]
   let value = if total == 0 { 1.0 } else { done as f32 / total as f32 };
   Panel {
      image:    None,
      title:    "Closing DMs".to_owned(),
      subtitle: format!("{done} of {total}"),
      progress: Some(PanelProgress {
         value,
         start: String::new(),
         end: String::new(),
      }),
      buttons:  vec![PanelButton {
         tag:    STOP,
         label:  "Stop".to_owned(),
         icon:   None,
         active: false,
      }],
   }
}

async fn ask(count: usize) -> bool {
   let rows = [
      Choice {
         label:  "Close them".to_owned(),
         icon:   None,
         danger: true,
      },
      Choice {
         label:  "Cancel".to_owned(),
         icon:   None,
         danger: false,
      },
   ];
   let text = format!("{} will close. Group DMs stay. You can open them again later.", plural(count, "DM"));
   choose(Some("Close all DMs?".to_owned()), Some(text), Vec::from(rows)).await == Some(0)
}

async fn close_all() -> Result<(), String> {
   let options = Options::load();
   let keep = Keep {
      friends: if options.keep_friends { friends().await? } else { Vec::new() },
      listed:  logic::ids(&options.keep_list),
   };
   let targets = logic::to_close(&dms().await?, &keep);
   if targets.is_empty() {
      toast("No DMs to close");
      return Ok(());
   }
   if options.confirm && !ask(targets.len()).await {
      return Ok(());
   }
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
   let delay = options.delay_ms.clamp(0.0, 10_000.0) as u32;
   STOPPED.set(false);
   let shown: Option<UserPanel> = add_user_panel(Some(&panel(0, targets.len()))).ok();
   let mut closed = 0;
   for channel in &targets {
      if STOPPED.get() {
         break;
      }
      let reply = send(Write {
         method: WriteMethod::Delete,
         path:   format!("/channels/{channel}"),
         body:   None,
      })
      .await;
      match reply {
         Ok(reply) if reply.status < 300 => closed += 1,
         Ok(reply) => write(Level::Warn, &format!("hc-close-all-dms: status {}", reply.status)),
         Err(err) => write(Level::Warn, &format!("hc-close-all-dms: {err:?}")),
      }
      if let Some(shown) = &shown {
         shown.update(Some(&panel(closed, targets.len())));
      }
      sleep(delay).await;
   }
   drop(shown);
   let stopped = if STOPPED.get() { ", stopped early" } else { "" };
   toast(&format!("Closed {}{stopped}", plural(closed, "DM")));
   Ok(())
}

struct CloseAllDms;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_read, discord_write],
   description: "Closes every one-to-one DM at once, from a button or the menu on a person or a server, keeping the people you list. Group DMs stay",
   version: "0.2.1",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for CloseAllDms {
   async fn init() -> Result<(), String> {
      sync_rows(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      sync_rows(&options);
   }

   async fn menu_action(tag: u32, _child: Option<u32>, target: MenuTarget, id: u64) {
      if tag == KEEP_ROW && matches!(target, MenuTarget::User) {
         toggle_keep(id);
         return;
      }
      run_close().await;
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if !matches!(event, Event::Press) {
         return;
      }
      match tag {
         STOP => STOPPED.set(true),
         OPEN => run_close().await,
         _ => {},
      }
   }
}
