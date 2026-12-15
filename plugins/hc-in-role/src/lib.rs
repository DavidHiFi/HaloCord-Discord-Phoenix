//! In Role: who has a role, from `/inrole`, a message that mentions the role, the Roles row on a
//! person's menu or a click on a role in a profile or the member list (Equicord's ClickableRoles).
//!
//! The list is the members the client has cached plus the ones Discord names when asked, which is at
//! most 100 a role. For @everyone, or when Discord refuses, it is the cached members alone.

mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
   commands::{
      Command,
      CommandOption,
      CommandShape,
      Invocation,
      OptionKind,
      OptionValue,
      Outcome,
      declare_command,
   },
   discord::get,
   entities::Message,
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
      Action,
      Align,
      Button,
      ButtonStyle,
      Choice,
      Component,
      MenuAction,
      MenuTarget,
      MessageAction,
      Mounted,
      Node,
      RoleHook,
      Scroll,
      Space,
      Stack,
      Text,
      TextStyle,
      add_menu_action,
      add_message_action,
      choose,
      copy,
      current_place,
      hook_role_presses,
      insert_composer,
      open_page,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "commandName",
      title = "Command name",
      description = "What you type after the slash. Lowercase letters, digits, - and _",
      default = "inrole"
   )]
   name:    String,
   #[setting(
      key = "messageRow",
      title = "Message menu row",
      description = "Add a row to the menu of messages that mention a role",
      default = true
   )]
   row:     bool,
   #[setting(
      key = "personRow",
      title = "Person menu row",
      description = "Add a Roles row to a person's right-click menu in a server. Pick one of their \
                     roles to see who else has it",
      default = true
   )]
   person:  bool,
   #[setting(
      key = "roleClick",
      title = "Click a role",
      description = "Left-click a role in someone's profile, or its heading in the member list, to \
                     see who has it",
      default = true
   )]
   click:   bool,
   #[setting(
      key = "maxPeople",
      title = "Most people shown",
      description = "How many rows the page shows at most",
      default = 200.0
   )]
   limit:   f64,
   #[setting(
      key = "addSpace",
      title = "Space after a mention",
      description = "Type a space after a mention from the page",
      default = true
   )]
   space:   bool,
}

const COMMAND: u32 = 1;
const PAGE: u32 = 2;
const STATIC: u32 = 3;
const MESSAGE_ROW: u32 = 4;
const PERSON_ROW: u32 = 5;
const ROLE_CLICK: u32 = 6;
/// Row buttons: two tags per person from here, mention then copy.
const ROWS: u32 = 1000;

/// Members of server ?1 holding role ?2 (the server's own id is @everyone), named from the cache.
/// Member keys are `guild:user`, both zero-padded to 20 digits.
const MEMBERS: &str = "SELECT ltrim(substr(m.k, 22), '0'),
   json_extract(CAST(m.v AS TEXT), '$.nick'),
   json_extract(CAST(u.v AS TEXT), '$.global_name'),
   json_extract(CAST(u.v AS TEXT), '$.username')
   FROM members m LEFT JOIN users u ON u.k = substr(m.k, 22)
   WHERE m.k >= printf('%020d:', ?1) AND m.k < printf('%020d;', ?1)
   AND (?2 = ?1 OR EXISTS (SELECT 1 FROM json_each(CAST(m.v AS TEXT), '$.roles') r
      WHERE r.value = ?2))";

const ROLE_NAME: &str = "SELECT json_extract(r.value, '$.name')
   FROM guilds g, json_each(CAST(g.v AS TEXT), '$.roles') r
   WHERE g.k = printf('%020d', ?1) AND json_extract(r.value, '$.id') = ?2";

/// The server that has role ?1. Role ids are unique across servers.
const ROLE_SERVER: &str = "SELECT ltrim(g.k, '0') FROM guilds g
   WHERE EXISTS (SELECT 1 FROM json_each(CAST(g.v AS TEXT), '$.roles') r
      WHERE json_extract(r.value, '$.id') = ?1)";

/// The users of JSON id list ?1 the cache can name. User keys are zero-padded to 20 digits.
const NAMES: &str = "SELECT ltrim(u.k, '0'),
   json_extract(CAST(u.v AS TEXT), '$.global_name'),
   json_extract(CAST(u.v AS TEXT), '$.username')
   FROM json_each(?1) want JOIN users u ON u.k = substr('00000000000000000000' || want.value, -20)";

/// The id and name of each role member ?2 holds in server ?1, highest first.
const THEIR_ROLES: &str = "SELECT json_extract(r.value, '$.id'), json_extract(r.value, '$.name')
   FROM guilds g, json_each(CAST(g.v AS TEXT), '$.roles') r, members m
   WHERE g.k = printf('%020d', ?1) AND m.k = printf('%020d:%020d', ?1, ?2)
   AND EXISTS (SELECT 1 FROM json_each(CAST(m.v AS TEXT), '$.roles') held
      WHERE held.value = json_extract(r.value, '$.id'))
   ORDER BY json_extract(r.value, '$.position') DESC";

struct Page {
   _mounted: Mounted,
   ids:      Vec<String>,
}

#[derive(Default)]
struct State {
   command: Option<Command>,
   row:     Option<Action>,
   person:  Option<Action>,
   click:   Option<RoleHook>,
   page:    Option<Page>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn declare() -> Result<(), String> {
   let name = logic::command_name(&Options::load().name).unwrap_or_else(|| "inrole".to_owned());
   STATE.with_borrow_mut(|state| state.command = None);
   let shape = CommandShape::Options(vec![CommandOption {
      name: "role".to_owned(),
      description: "The role".to_owned(),
      kind: OptionKind::Role,
      required: true,
      ..Default::default()
   }]);
   let command = declare_command(COMMAND, &name, "Lists who has a role in this server", None, &shape)
      .map_err(|err| format!("/{name}: {err:?}"))?;
   STATE.with_borrow_mut(|state| state.command = Some(command));
   Ok(())
}

fn add_row(on: bool) -> Result<(), String> {
   STATE.with_borrow_mut(|state| state.row = None);
   if !on {
      return Ok(());
   }
   let row = MessageAction {
      row:         Choice {
         label:  "Members in Role".to_owned(),
         icon:   None,
         danger: false,
      },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   };
   let action =
      add_message_action(MESSAGE_ROW, &row).map_err(|err| format!("message row: {}", err.name()))?;
   STATE.with_borrow_mut(|state| state.row = Some(action));
   Ok(())
}

fn add_person_row(on: bool) -> Result<(), String> {
   STATE.with_borrow_mut(|state| state.person = None);
   if !on {
      return Ok(());
   }
   let row = MenuAction {
      row:         Choice {
         label:  "Roles".to_owned(),
         icon:   None,
         danger: false,
      },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   };
   let action = add_menu_action(PERSON_ROW, MenuTarget::User, &row)
      .map_err(|err| format!("person row: {}", err.name()))?;
   STATE.with_borrow_mut(|state| state.person = Some(action));
   Ok(())
}

fn hook_clicks(on: bool) -> Result<(), String> {
   STATE.with_borrow_mut(|state| state.click = None);
   if !on {
      return Ok(());
   }
   let hook = hook_role_presses(ROLE_CLICK).map_err(|err| format!("role clicks: {}", err.name()))?;
   STATE.with_borrow_mut(|state| state.click = Some(hook));
   Ok(())
}

/// Opens the page of `role`, in whichever server it belongs to.
async fn show_clicked(role: u64) -> Result<(), String> {
   let rows = sql(ROLE_SERVER.to_owned(), vec![role.to_string()]).await?.rows;
   let guild = rows
      .first()
      .and_then(|row| text(row.first())?.parse().ok())
      .ok_or("this role's server is not loaded")?;
   show(guild, role).await
}

/// Asks which of `user`'s roles in `guild` to look at, then opens its page.
async fn pick_role(guild: u64, user: u64) -> Result<(), String> {
   let rows = sql(THEIR_ROLES.to_owned(), vec![guild.to_string(), user.to_string()]).await?.rows;
   let roles: Vec<(u64, String)> = rows
      .iter()
      .filter_map(|row| Some((text(row.first())?.parse().ok()?, text(row.get(1))?)))
      .collect();
   if roles.is_empty() {
      toast("No roles loaded for this person here");
      return Ok(());
   }
   let choices = roles
      .iter()
      .map(|(_, name)| Choice {
         label:  name.clone(),
         icon:   None,
         danger: false,
      })
      .collect();
   let picked = choose(Some("Who else has this role?".to_owned()), None, choices).await;
   match picked.and_then(|index| roles.get(index as usize)) {
      Some(&(role, _)) => show(guild, role).await,
      None => Ok(()),
   }
}

fn text(cell: Option<&Cell>) -> Option<String> {
   match cell {
      Some(Cell::Text(text)) => Some(text.clone()),
      Some(Cell::Blob(bytes)) => String::from_utf8(bytes.clone()).ok(),
      Some(Cell::Integer(n)) => Some(n.to_string()),
      _ => None,
   }
}

fn node(tag: u32, component: &Component) -> Result<Node, String> {
   Node::create(tag, component).map_err(|err| format!("{err:?}"))
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack {
      gap,
      align,
      wrap: false,
   }
}

fn label_node(value: String, style: TextStyle) -> Result<Node, String> {
   node(STATIC, &Component::Text(Text {
      value,
      style,
      color: None,
   }))
}

fn button(tag: u32, label: &str) -> Result<Node, String> {
   node(tag, &Component::Button(Button {
      label:    label.to_owned(),
      icon:     None,
      style:    ButtonStyle::Secondary,
      active:   false,
      disabled: false,
   }))
}

/// The ids Discord lists for `role`, at most [`logic::SERVER_MOST`].
async fn server_ids(guild: u64, role: u64) -> Result<Vec<String>, String> {
   let reply = get(format!("/guilds/{guild}/roles/{role}/member-ids"))
      .await
      .map_err(|err| err.name().to_owned())?;
   if reply.status != 200 {
      return Err(format!("Discord answered {}", reply.status));
   }
   let list = Value::parse(&reply.body).ok_or("Discord's answer was not readable")?.items();
   Ok(list.iter().filter_map(|id| id.text()).filter(|id| logic::is_id(id)).collect())
}

/// `ids` with the best name the cache has for each.
async fn named(ids: Vec<String>) -> Vec<(String, String)> {
   let wanted = format!("[{}]", ids.iter().map(|id| format!("\"{id}\"")).collect::<Vec<_>>().join(","));
   let rows = match sql(NAMES.to_owned(), vec![wanted]).await {
      Ok(rows) => rows.rows,
      Err(err) => {
         write(Level::Warn, &format!("in-role: names: {err}"));
         Vec::new()
      },
   };
   ids.into_iter()
      .map(|id| {
         let row = rows.iter().find(|row| text(row.first()).as_deref() == Some(id.as_str()));
         let cell = |n: usize| row.and_then(|row| text(row.get(n)));
         let name = logic::label(None, cell(1).as_deref(), cell(2).as_deref(), &id);
         (id, name)
      })
      .collect()
}

/// Opens the page of members of `guild` who hold `role`.
async fn show(guild: u64, role: u64) -> Result<(), String> {
   let options = Options::load();
   let args = vec![guild.to_string(), role.to_string()];
   let role_name = if guild == role {
      Some("everyone".to_owned())
   } else {
      sql(ROLE_NAME.to_owned(), args.clone())
         .await
         .ok()
         .and_then(|rows| text(rows.rows.first()?.first()))
   }
   .unwrap_or_else(|| role.to_string());
   let rows = sql(MEMBERS.to_owned(), args).await?.rows;
   let mut people: Vec<(String, String)> = rows
      .iter()
      .filter_map(|row| {
         let id = text(row.first())?;
         let name = logic::label(
            text(row.get(1)).as_deref(),
            text(row.get(2)).as_deref(),
            text(row.get(3)).as_deref(),
            &id,
         );
         Some((id, name))
      })
      .collect();
   let asked = if guild == role {
      None
   } else {
      match server_ids(guild, role).await {
         Ok(ids) => Some(ids),
         Err(err) => {
            write(Level::Warn, &format!("in-role: member ids: {err}"));
            None
         },
      }
   };
   let note = logic::note(asked.as_ref().map(Vec::len));
   let mut missing = asked.unwrap_or_default();
   missing.retain(|id| !people.iter().any(|(known, _)| known == id));
   if !missing.is_empty() {
      people.extend(named(missing).await);
   }
   people.sort_by_key(|(_, name)| name.to_lowercase());
   let total = people.len();
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
   let limit = options.limit.clamp(1.0, 2000.0) as usize;
   people.truncate(limit);

   let root = node(PAGE, &Component::Column(stack(Space::Md, Align::Stretch)))?;
   let heading = match total {
      0 => format!("Nobody found with @{role_name}."),
      1 => format!("1 member has @{role_name}"),
      n if n > limit => format!("{n} members have @{role_name}, first {limit} shown"),
      n => format!("{n} members have @{role_name}"),
   };
   root.insert(&label_node(heading, TextStyle::Heading)?, None);
   root.insert(
      &label_node(note.to_owned(), TextStyle::Muted)?,
      None,
   );
   let list = node(STATIC, &Component::Scroll(Scroll {
      max_height: None,
      columns:    1,
   }))?;
   let mut tag = ROWS;
   for (_, name) in &people {
      let row = node(STATIC, &Component::Row(stack(Space::Sm, Align::Center)))?;
      row.insert(&label_node(name.clone(), TextStyle::Body)?, None);
      row.insert(&button(tag, "Mention")?, None);
      row.insert(&button(tag + 1, "Copy ID")?, None);
      list.insert(&row, None);
      tag += 2;
   }
   root.insert(&list, None);
   let mounted = open_page(&format!("In @{role_name}"), &root).map_err(|err| format!("{err:?}"))?;
   STATE.with_borrow_mut(|state| {
      state.page = Some(Page {
         _mounted: mounted,
         ids:      people.into_iter().map(|(id, _)| id).collect(),
      });
   });
   Ok(())
}

struct InRole;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, discord_read],
   description: "See who has a role, with /inrole, from a message that mentions it, a person's menu or a click on a role",
   version: "0.3.0",
   author: "DavidHiFi",
)]
impl Plugin for InRole {
   async fn init() -> Result<(), String> {
      declare()?;
      let options = Options::load();
      add_row(options.row)?;
      // The command and message row work without these.
      for done in [add_person_row(options.person), hook_clicks(options.click)] {
         if let Err(err) = done {
            write(Level::Warn, &format!("in-role: {err}"));
         }
      }
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      let done = match key {
         OptionsKey::Name => declare(),
         OptionsKey::Row => add_row(settings.row),
         OptionsKey::Person => add_person_row(settings.person),
         OptionsKey::Click => hook_clicks(settings.click),
         _ => Ok(()),
      };
      if let Err(err) = done {
         toast(&format!("In Role: {err}"));
      }
   }

   async fn invoked(_tag: u32, invocation: Invocation, place: Place) -> Outcome {
      let Some(guild) = place.guild else {
         return Outcome::Reply("Run this in a server.".to_owned());
      };
      let role = invocation.arguments.iter().find_map(|arg| match arg.value {
         OptionValue::Role(id) | OptionValue::Mentionable(id) => Some(id),
         _ => None,
      });
      let Some(role) = role else {
         return Outcome::Reply("Pick a role.".to_owned());
      };
      match show(guild, role).await {
         Ok(()) => Outcome::None,
         Err(err) => Outcome::Reply(format!("Could not open the list: {err}")),
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      let content = message.content().unwrap_or_default();
      message.guild().is_some() && !logic::role_mentions(&content).is_empty()
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let guild = message.guild().or_else(|| current_place().guild);
      let role = logic::role_mentions(&message.content().unwrap_or_default()).first().copied();
      let (Some(guild), Some(role)) = (guild, role) else {
         toast("This message does not mention a role");
         return;
      };
      if let Err(err) = show(guild, role).await {
         toast(&format!("Could not open the list: {err}"));
      }
   }

   fn menu_action_visible(_tag: u32, target: MenuTarget, _id: u64) -> bool {
      target == MenuTarget::User && current_place().guild.is_some()
   }

   fn menu_children(_tag: u32, _target: MenuTarget, _id: u64) -> Vec<Choice> {
      Vec::new()
   }

   async fn menu_action(_tag: u32, _child: Option<u32>, _target: MenuTarget, id: u64) {
      let Some(guild) = current_place().guild else {
         toast("Open a server first");
         return;
      };
      if let Err(err) = pick_role(guild, id).await {
         toast(&format!("Could not open the list: {err}"));
      }
   }

   async fn role_press(_tag: u32, role: u64) {
      if let Err(err) = show_clicked(role).await {
         toast(&format!("Could not open the list: {err}"));
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag == PAGE && matches!(event, Event::Dismissed) {
         STATE.with_borrow_mut(|state| state.page = None);
         return;
      }
      if tag < ROWS || !matches!(event, Event::Press) {
         return;
      }
      let index = ((tag - ROWS) / 2) as usize;
      let Some(id) = STATE.with_borrow(|state| state.page.as_ref()?.ids.get(index).cloned()) else {
         return;
      };
      if (tag - ROWS) % 2 == 0 {
         let space = if Options::load().space { " " } else { "" };
         match insert_composer(&format!("<@{id}>{space}")) {
            Ok(()) => toast("Typed the mention in the message box"),
            Err(err) => toast(&format!("Could not type the mention ({err:?})")),
         }
      } else {
         copy(&id);
         toast("Copied the user ID");
      }
   }
}
