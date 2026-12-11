mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use logic::{
   Access,
   Hit,
   Landing,
   Mode,
   Overwrite,
   Spot,
};
use sunbird::plugin::{
   host::current_user,
   json::{
      Kind,
      Value,
   },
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
      Align,
      Button,
      ButtonStyle,
      Component,
      Dialog,
      DialogSize,
      Icon,
      Input,
      InputStyle,
      Mounted,
      Node,
      Scroll,
      Shortcut,
      Space,
      Stack,
      Text,
      TextStyle,
      UiError,
      add_shortcut,
      mount,
      navigate,
      open_dialog,
      open_url,
      toast,
   },
};
use sunbird_sdk::Slot;

const BUTTON: u32 = 1;
const DIALOG: u32 = 2;
const SEARCH: u32 = 3;
const CLOSE: u32 = 4;
const SHORTCUT: u32 = 5;
/// `HIT + n` opens the n-th result.
const HIT: u32 = 1000;
/// Most channels one search reads from the cache before ranking.
const MOST_READ: usize = 1000;

/// Discord's magnifying glass, 24 by 24.
const SEARCH_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" fill-rule="evenodd" d="M15.62 17.03a9 9 0 1 1 1.41-1.41l4.68 4.67a1 1 0 0 1-1.42 1.42l-4.67-4.68ZM17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0Z" clip-rule="evenodd"/></svg>"#;

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum LandOn {
   #[choice(value = "last", label = "The channel you last had open there")]
   Last,
   #[choice(value = "first", label = "The first channel you can see")]
   First,
   #[choice(value = "system", label = "The server's welcome messages channel")]
   System,
   #[choice(value = "rules", label = "The server's rules channel")]
   Rules,
}

impl LandOn {
   fn landing(self) -> Landing {
      match self {
         Self::Last => Landing::Last,
         Self::First => Landing::First,
         Self::System => Landing::System,
         Self::Rules => Landing::Rules,
      }
   }
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showButton",
      title = "Search button",
      description = "Show the search button at the top of the server list",
      default = true
   )]
   button:   bool,
   #[setting(
      key = "buttonLabel",
      title = "Button text",
      description = "Words beside the magnifying glass. Leave empty for just the icon",
      default = ""
   )]
   label:    String,
   #[setting(
      key = "shortcut",
      title = "Shortcut",
      description = "Keys that open the search, like Ctrl+Shift+F. Needs Ctrl or Alt. Empty for \
                     none",
      default = ""
   )]
   shortcut: String,
   #[setting(
      key = "searchChannels",
      title = "Find channels too",
      description = "List text, announcement and forum channels as well as servers",
      default = true
   )]
   channels: bool,
   #[setting(
      key = "landOn",
      title = "Opening a server goes to",
      description = "Which channel a server opens on",
      default = LandOn::Last
   )]
   land_on:  LandOn,
   #[setting(
      key = "mostResults",
      title = "Most results",
      description = "How many matches the list shows, from 1 to 200",
      default = 50.0
   )]
   most:     f64,
   #[setting(
      key = "placeholder",
      title = "Search box hint",
      description = "The grey text in the empty search box",
      default = "Where would you like to go?"
   )]
   hint:     String,
}

/// A server from the cache, with what the access check needs.
struct Server {
   id:       u64,
   name:     String,
   owner:    Option<u64>,
   system:   Option<u64>,
   rules:    Option<u64>,
   everyone: u64,
   roles:    HashMap<u64, u64>,
}

/// The open dialog. Dropping it closes the dialog and frees everything it
/// loaded.
struct Shown {
   _dialog: Mounted,
   root:    Node,
   list:    Option<Node>,
   hits:    Vec<Hit>,
   servers: Vec<Server>,
   access:  HashMap<u64, Access>,
}

#[derive(Default)]
struct State {
   button:     Option<(Node, Mounted)>,
   shortcut:   Option<Mounted>,
   shown:      Option<Shown>,
   /// Counts searches so a slow one never draws over a newer one.
   generation: u32,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn button(label: String, icon: Option<Icon>, style: ButtonStyle) -> Component {
   Component::Button(Button {
      label,
      icon,
      style,
      active: false,
      disabled: false,
   })
}

fn line(value: String, style: TextStyle) -> Component {
   Component::Text(Text {
      value,
      style,
      color: None,
   })
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack {
      gap,
      align,
      wrap: false,
   }
}

fn cell_text(cell: &Cell) -> Option<String> {
   match cell {
      Cell::Text(text) => Some(text.clone()),
      Cell::Blob(bytes) => String::from_utf8(bytes.clone()).ok(),
      Cell::Integer(number) => Some(number.to_string()),
      _ => None,
   }
}

fn cell_id(cell: &Cell) -> Option<u64> {
   match cell {
      Cell::Integer(number) => u64::try_from(*number).ok(),
      _ => cell_text(cell)?.trim().parse().ok(),
   }
}

fn cell_int(cell: &Cell) -> Option<i64> {
   match cell {
      Cell::Integer(number) => Some(*number),
      Cell::Real(number) => Some(*number as i64),
      _ => cell_text(cell)?.trim().parse().ok(),
   }
}

/// Each row's cells, or none with a warning when the cache refused the query.
async fn query(text: &str, args: Vec<String>) -> Vec<Vec<Cell>> {
   match sql(text.to_owned(), args).await {
      Ok(rows) => rows.rows,
      Err(err) => {
         write(
            Level::Warn,
            &format!("hc-server-search: cache query failed: {err}"),
         );
         Vec::new()
      },
   }
}

fn json_id(json: &Value, key: &str) -> Option<u64> {
   let value = json.get(key)?;
   value
      .text()
      .and_then(|text| text.parse().ok())
      .or_else(|| value.unsigned())
}

fn json_bits(json: &Value, key: &str) -> u64 {
   json
      .get(key)
      .map(|value| {
         value
            .text()
            .map(|text| logic::bits(&text))
            .or_else(|| value.unsigned())
            .unwrap_or(0)
      })
      .unwrap_or(0)
}

/// A channel's permission overwrites from their JSON text.
fn overwrites(text: Option<String>) -> Vec<Overwrite> {
   let Some(list) = text.as_deref().and_then(Value::parse) else {
      return Vec::new();
   };
   if list.kind() != Kind::Array {
      return Vec::new();
   }
   list
      .items()
      .iter()
      .filter_map(|item| {
         let kind = item.get("type")?;
         let member = kind.integer() == Some(1) || kind.text().as_deref() == Some("member");
         Some(Overwrite {
            id: json_id(item, "id")?,
            member,
            allow: json_bits(item, "allow"),
            deny: json_bits(item, "deny"),
         })
      })
      .collect()
}

const FIELD: &str = "json_extract(CAST(v AS TEXT), ";

/// `$.properties.<name>` or `$.<name>`, for both shapes the cache keeps servers
/// in.
fn guild_field(name: &str) -> String {
   format!("COALESCE({FIELD}'$.properties.{name}'), {FIELD}'$.{name}'))")
}

async fn load_servers() -> Vec<Server> {
   let text = format!(
      "SELECT k, {}, {}, {}, {}, {FIELD}'$.roles') FROM guilds",
      guild_field("name"),
      guild_field("owner_id"),
      guild_field("system_channel_id"),
      guild_field("rules_channel_id"),
   );
   query(&text, Vec::new())
      .await
      .iter()
      .filter_map(|row| {
         let id = cell_id(row.first()?)?;
         let roles: HashMap<u64, u64> = row
            .get(5)
            .and_then(cell_text)
            .as_deref()
            .and_then(Value::parse)
            .filter(|list| list.kind() == Kind::Array)
            .map(|list| list.items())
            .unwrap_or_default()
            .iter()
            .filter_map(|role| Some((json_id(role, "id")?, json_bits(role, "permissions"))))
            .collect();
         Some(Server {
            id,
            name: row
               .get(1)
               .and_then(cell_text)
               .unwrap_or_else(|| id.to_string()),
            owner: row.get(2).and_then(cell_id),
            system: row.get(3).and_then(cell_id),
            rules: row.get(4).and_then(cell_id),
            everyone: roles.get(&id).copied().unwrap_or(logic::VIEW_CHANNEL),
            roles,
         })
      })
      .collect()
}

/// The user's roles in `guild`, from their own member entry.
async fn my_roles(guild: u64, me: u64) -> Option<Vec<u64>> {
   let rows = query(
      &format!("SELECT {FIELD}'$.roles') FROM members WHERE k = ? LIMIT 1"),
      vec![logic::member_key(guild, me)],
   )
   .await;
   let text = rows.first()?.first().and_then(cell_text)?;
   let list = Value::parse(&text).filter(|list| list.kind() == Kind::Array)?;
   Some(
      list
         .items()
         .iter()
         .filter_map(|item| {
            item
               .text()
               .and_then(|t| t.parse().ok())
               .or_else(|| item.unsigned())
         })
         .collect(),
   )
}

/// What the user may see in each of `guilds`, loading what the dialog has not
/// seen yet.
async fn access_for(guilds: &[u64], me: u64) -> HashMap<u64, Access> {
   let mut known: HashMap<u64, Access> = STATE.with_borrow(|state| {
      let Some(shown) = &state.shown else {
         return HashMap::new();
      };
      guilds
         .iter()
         .filter_map(|g| Some((*g, shown.access.get(g)?.clone())))
         .collect()
   });
   for guild in guilds {
      if known.contains_key(guild) {
         continue;
      }
      let roles = my_roles(*guild, me).await;
      let access = STATE.with_borrow(|state| {
         let server = state
            .shown
            .as_ref()?
            .servers
            .iter()
            .find(|s| s.id == *guild)?;
         Some(match &roles {
            Some(roles) => {
               let bits: Vec<u64> = roles
                  .iter()
                  .filter_map(|r| server.roles.get(r).copied())
                  .collect();
               Access {
                  base:  logic::base(server.everyone, &bits),
                  owner: server.owner == Some(me),
                  roles: roles.clone(),
                  known: true,
               }
            },
            None => {
               Access {
                  owner: server.owner == Some(me),
                  ..Access::default()
               }
            },
         })
      });
      let access = access.unwrap_or_default();
      STATE.with_borrow_mut(|state| {
         if let Some(shown) = state.shown.as_mut() {
            shown.access.insert(*guild, access.clone());
         }
      });
      known.insert(*guild, access);
   }
   known
}

/// Channels whose names hold `needle` that the user can see.
async fn channel_hits(needle: &str, me: u64) -> Vec<Hit> {
   let types = logic::SEARCHED_TYPES.map(|t| t.to_string()).join(",");
   let text = format!(
      "SELECT k, {FIELD}'$.name'), {FIELD}'$.permission_overwrites') FROM channels WHERE \
       {FIELD}'$.type') IN ({types}) AND {FIELD}'$.name') LIKE ? ESCAPE '\\' LIMIT {MOST_READ}"
   );
   let rows = query(&text, vec![logic::like_pattern(needle)]).await;
   let mut found = Vec::new();
   for row in &rows {
      let Some(key) = row.first().and_then(cell_text) else {
         continue;
      };
      let Some((guild, channel)) = key.split_once(':') else {
         continue;
      };
      let (Ok(guild), Ok(channel)) = (guild.parse::<u64>(), channel.parse::<u64>()) else {
         continue;
      };
      let Some(name) = row.get(1).and_then(cell_text) else {
         continue;
      };
      let Some(rank) = logic::rank(&name, needle) else {
         continue;
      };
      found.push((
         guild,
         channel,
         name,
         rank,
         overwrites(row.get(2).and_then(cell_text)),
      ));
   }
   let mut guilds: Vec<u64> = found.iter().map(|f| f.0).collect();
   guilds.sort_unstable();
   guilds.dedup();
   let access = access_for(&guilds, me).await;
   let names: HashMap<u64, String> = STATE.with_borrow(|state| {
      state
         .shown
         .as_ref()
         .map(|shown| {
            shown
               .servers
               .iter()
               .map(|s| (s.id, s.name.clone()))
               .collect()
         })
         .unwrap_or_default()
   });
   found
      .into_iter()
      .filter(|(guild, ..)| names.contains_key(guild))
      .filter(|(guild, _, _, _, rules)| {
         access
            .get(guild)
            .is_none_or(|access| logic::can_view(access, *guild, me, rules))
      })
      .map(|(guild, channel, name, rank, _)| {
         Hit {
            guild,
            channel: Some(channel),
            name,
            server: names.get(&guild).cloned().unwrap_or_default(),
            rank,
         }
      })
      .collect()
}

fn server_hits(needle: &str) -> Vec<Hit> {
   STATE.with_borrow(|state| {
      let Some(shown) = &state.shown else {
         return Vec::new();
      };
      shown
         .servers
         .iter()
         .filter_map(|server| {
            Some(Hit {
               guild:   server.id,
               channel: None,
               name:    server.name.clone(),
               server:  String::new(),
               rank:    logic::rank(&server.name, needle)?,
            })
         })
         .collect()
   })
}

async fn search(text: String) {
   let generation = STATE.with_borrow_mut(|state| {
      state.generation = state.generation.wrapping_add(1);
      state.generation
   });
   let options = Options::load();
   let (mode, needle) = logic::parse_query(&text);
   let mut hits = Vec::new();
   if mode != Mode::Channels {
      hits.extend(server_hits(&needle));
   }
   let wants_channels = match mode {
      Mode::Channels => true,
      Mode::Servers => false,
      Mode::All => options.channels && !needle.is_empty(),
   };
   if wants_channels && !needle.is_empty() {
      hits.extend(channel_hits(&needle, current_user().unwrap_or(0)).await);
   }
   logic::sort_hits(&mut hits, logic::most(options.most));
   let empty = if mode == Mode::Channels && needle.is_empty() {
      "Type part of a channel's name."
   } else {
      "Nothing found."
   };
   STATE.with_borrow_mut(|state| {
      if state.generation != generation {
         return;
      }
      if let Some(shown) = state.shown.as_mut()
         && let Err(err) = draw(shown, hits, empty)
      {
         toast(&format!(
            "Server Search: could not draw the results ({})",
            err.name()
         ));
      }
   });
}

fn draw(shown: &mut Shown, hits: Vec<Hit>, empty: &str) -> Result<(), UiError> {
   let list = Node::create(
      DIALOG,
      &Component::Scroll(Scroll {
         max_height: Some(420),
         columns:    1,
      }),
   )?;
   if hits.is_empty() {
      list.insert(
         &Node::create(DIALOG, &line(empty.to_owned(), TextStyle::Muted))?,
         None,
      );
   }
   for (n, hit) in hits.iter().enumerate() {
      let node = Node::create(
         HIT + n as u32,
         &button(logic::label(hit), None, ButtonStyle::Ghost),
      )?;
      list.insert(&node, None);
   }
   if let Some(old) = shown.list.take() {
      shown.root.remove(&old);
   }
   shown.root.insert(&list, None);
   shown.list = Some(list);
   shown.hits = hits;
   Ok(())
}

async fn open_search() {
   STATE.with_borrow_mut(|state| state.shown = None);
   let options = Options::load();
   let opened = (|| {
      let root = Node::create(DIALOG, &Component::Column(stack(Space::Md, Align::Stretch)))?;
      root.insert(
         &Node::create(
            SEARCH,
            &Component::Input(Input {
               initial:     String::new(),
               placeholder: options.hint.clone(),
               style:       InputStyle::Search,
               multiline:   false,
            }),
         )?,
         None,
      );
      root.insert(
         &Node::create(
            DIALOG,
            &line(
               "Start with * for servers only or # for channels only.".to_owned(),
               TextStyle::Muted,
            ),
         )?,
         None,
      );
      let footer = Node::create(DIALOG, &Component::Row(stack(Space::Sm, Align::End)))?;
      footer.insert(
         &Node::create(
            CLOSE,
            &button("Close".to_owned(), None, ButtonStyle::Secondary),
         )?,
         None,
      );
      let dialog = Dialog {
         title:    "Search".to_owned(),
         subtitle: None,
         size:     DialogSize::Medium,
      };
      let mounted = open_dialog(&dialog, &root, Some(&footer))?;
      Ok::<_, UiError>(Shown {
         _dialog: mounted,
         root,
         list: None,
         hits: Vec::new(),
         servers: Vec::new(),
         access: HashMap::new(),
      })
   })();
   match opened {
      Ok(shown) => STATE.with_borrow_mut(|state| state.shown = Some(shown)),
      Err(err) => {
         toast(&format!(
            "Server Search: could not open the search ({})",
            err.name()
         ));
         return;
      },
   }
   let servers = load_servers().await;
   let loaded = STATE.with_borrow_mut(|state| {
      let shown = state.shown.as_mut()?;
      shown.servers = servers;
      Some(())
   });
   if loaded.is_some() {
      search(String::new()).await;
   }
}

/// Where a server press lands, or none when Discord should pick the last open
/// channel.
async fn landing_channel(guild: u64, land_on: Landing, me: u64) -> Option<u64> {
   if land_on == Landing::Last {
      return None;
   }
   let text = format!(
      "SELECT k, {FIELD}'$.type'), {FIELD}'$.position'), {FIELD}'$.parent_id'), \
       {FIELD}'$.permission_overwrites') FROM channels WHERE k LIKE ?"
   );
   let rows = query(&text, vec![format!("{}:%", logic::key(guild))]).await;
   let access = access_for(&[guild], me)
      .await
      .remove(&guild)
      .unwrap_or_default();
   let mut categories = HashMap::new();
   let mut candidates = Vec::new();
   for row in &rows {
      let Some(id) = row
         .first()
         .and_then(cell_text)
         .and_then(|k| k.split_once(':')?.1.parse().ok())
      else {
         continue;
      };
      let kind = row.get(1).and_then(cell_int).unwrap_or(-1);
      let position = row.get(2).and_then(cell_int).unwrap_or(0);
      if kind == 4 {
         categories.insert(id, position);
      } else if logic::SEARCHED_TYPES.contains(&kind) {
         let parent = row.get(3).and_then(cell_id);
         let visible = logic::can_view(
            &access,
            guild,
            me,
            &overwrites(row.get(4).and_then(cell_text)),
         );
         candidates.push((id, position, parent, visible));
      }
   }
   let spots: Vec<Spot> = candidates
      .into_iter()
      .map(|(id, position, parent, visible)| {
         Spot {
            id,
            position,
            parent_position: parent.map(|p| categories.get(&p).copied().unwrap_or(i64::MAX)),
            visible,
         }
      })
      .collect();
   let (system, rules) = STATE
      .with_borrow(|state| {
         let server = state
            .shown
            .as_ref()?
            .servers
            .iter()
            .find(|s| s.id == guild)?;
         Some((server.system, server.rules))
      })
      .unwrap_or((None, None));
   logic::landing(&spots, land_on, system, rules)
}

async fn go(n: usize) {
   let Some(hit) = STATE.with_borrow(|state| state.shown.as_ref()?.hits.get(n).cloned()) else {
      return;
   };
   let opened = match hit.channel {
      Some(channel) => navigate(Some(hit.guild), channel, None),
      None => {
         match landing_channel(
            hit.guild,
            Options::load().land_on.landing(),
            current_user().unwrap_or(0),
         )
         .await
         {
            Some(channel) => navigate(Some(hit.guild), channel, None),
            None => open_url(&format!("discord://-/channels/{}", hit.guild)),
         }
      },
   };
   STATE.with_borrow_mut(|state| state.shown = None);
   if let Err(err) = opened {
      toast(&format!(
         "Server Search: could not open {} ({})",
         hit.name,
         err.name()
      ));
   }
}

fn place_button(options: &Options) {
   STATE.with_borrow_mut(|state| {
      state.button = None;
      if !options.button {
         return;
      }
      let icon = Some(Icon::Svg(SEARCH_SVG.to_owned()));
      let placed = Node::create(
         BUTTON,
         &button(
            options.label.trim().to_owned(),
            icon,
            ButtonStyle::Secondary,
         ),
      )
      .and_then(|node| Ok((mount(Slot::ServerList.name(), &node)?, node)));
      match placed {
         Ok((mounted, node)) => state.button = Some((node, mounted)),
         Err(err) => {
            toast(&format!(
               "Server Search: no room for the button ({})",
               err.name()
            ))
         },
      }
   });
}

fn place_shortcut(options: &Options) {
   let mounted = logic::shortcut(&options.shortcut).and_then(|keys| {
      add_shortcut(SHORTCUT, &Shortcut {
         key:   keys.key,
         ctrl:  keys.ctrl,
         shift: keys.shift,
         alt:   keys.alt,
      })
      .inspect_err(|err| {
         write(
            Level::Info,
            &format!("hc-server-search: no shortcut: {}", err.name()),
         )
      })
      .ok()
   });
   STATE.with_borrow_mut(|state| state.shortcut = mounted);
}

struct ServerSearch;

#[sunbird_sdk::plugin(
   name: "Server Search",
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Navigate your servers better with a quick search button",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for ServerSearch {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      place_button(&options);
      place_shortcut(&options);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      match key {
         OptionsKey::Button | OptionsKey::Label => place_button(&settings),
         OptionsKey::Shortcut => place_shortcut(&settings),
         _ => {},
      }
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      match (tag, event) {
         (BUTTON | SHORTCUT, UiEvent::Press) => open_search().await,
         (CLOSE, UiEvent::Press) | (DIALOG, UiEvent::Dismissed) => {
            STATE.with_borrow_mut(|state| state.shown = None);
         },
         (SEARCH, UiEvent::Input(text)) => search(text).await,
         (SEARCH, UiEvent::Submit(_)) => go(0).await,
         (tag, UiEvent::Press) if tag >= HIT => go((tag - HIT) as usize).await,
         _ => {},
      }
   }
}
