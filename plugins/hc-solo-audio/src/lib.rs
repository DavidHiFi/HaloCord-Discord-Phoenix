mod logic;

use std::{
   cell::{
      Cell,
      RefCell,
   },
   collections::{
      BTreeMap,
      BTreeSet,
      HashMap,
   },
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use hcs_logic::json::{
   array,
   object,
   string,
};
use logic::{
   Group,
   Target,
};
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      now,
      sleep,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   settings,
   storage,
   stores::{
      Cell as Column,
      sql,
   },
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
      Dialog,
      DialogSize,
      Image,
      Input,
      InputStyle,
      MenuAction,
      MenuTarget,
      Mounted,
      Node,
      Select,
      SelectEntry,
      Slider,
      Space,
      Stack,
      Text,
      TextStyle,
      Toggle,
      UiError,
      add_menu_action,
      mount,
      open_dialog,
      toast,
   },
   voice,
};
use sunbird_sdk::{
   Event,
   Slot,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "button",
      title = "Button near mute and deafen",
      description = "Opens Solo Audio Control. It is red while nobody is soloed",
      default = true
   )]
   button:     bool,
   #[setting(
      key = "unmuteOnDeselect",
      title = "Toggle off on re-click",
      description = "Re-clicking the same Solo target unmutes / restores everyone",
      default = true
   )]
   reclick:    bool,
   #[setting(
      key = "friendsOnly",
      title = "Keep friends audible",
      description = "When soloing, also keep friends audible (not just the target)",
      default = false
   )]
   friends:    bool,
   #[setting(
      key = "backgroundVolume",
      title = "Background volume",
      description = "Volume % for non-soloed users (0 = full mute, 100 = normal)",
      default = 0.0
   )]
   background: f64,
   #[setting(
      key = "groupsJson",
      title = "Saved groups",
      description = "Serialised solo groups (managed via context menu / button menu)",
      default = "[]"
   )]
   groups:     String,
}

impl Options {
   fn background(&self) -> u32 {
      logic::percent(&self.background.to_string(), 100).unwrap_or(0)
   }
}

const SOLO: u32 = 1;
const SOLOED: u32 = 2;
const GROUPS: u32 = 3;
const BUTTON: u32 = 4;
const VOICE: u32 = 5;
const DIALOG: u32 = 6;
const TABS: u32 = 7;
const DONE: u32 = 8;
const NAMING: u32 = 9;
const NAMING_TEXT: u32 = 10;
const NAMING_DONE: u32 = 11;
/// Tags from here on belong to the controls of the open tab, new ones each time it is drawn.
const CONTROLS: u32 = 100;
/// Who a solo changed and how they sounded before, kept so a restart can put it back.
const TOUCHED_KEY: &str = "touched";
/// The same from before 0.3.0: a voice channel, then the people muted in it.
const OLD_MUTED_KEY: &str = "group-muted";
const RELATIONSHIPS: &str = "SELECT CAST(v AS TEXT) FROM relationships";
const PERSON: &str = "SELECT COALESCE(json_extract(CAST(v AS TEXT), '$.global_name'), \
                      json_extract(CAST(v AS TEXT), '$.username')), \
                      json_extract(CAST(v AS TEXT), '$.avatar') FROM users WHERE k = ? LIMIT 1";
const ON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M15.16 16.51c-.57.28-1.16-.2-1.16-.83v-.14c0-.43.28-.8.63-1.02a3 3 0 0 0 0-5.04c-.35-.23-.63-.6-.63-1.02v-.14c0-.63.59-1.1 1.16-.83a5 5 0 0 1 0 9.02Z"/><path fill="currentColor" d="M12 3a1 1 0 0 0-1-1h-.06a1 1 0 0 0-.74.32L5.92 7H3a1 1 0 0 0-1 1v8a1 1 0 0 0 1 1h2.92l4.28 4.68a1 1 0 0 0 .74.32H11a1 1 0 0 0 1-1V3ZM15.1 20.75c-.58.14-1.1-.33-1.1-.92v-.03c0-.5.37-.92.85-1.05a7 7 0 0 0 0-13.5A1.11 1.11 0 0 1 14 4.2v-.03c0-.6.52-1.06 1.1-.92a9 9 0 0 1 0 17.5Z"/></svg>"#;
const OFF: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><mask id="line"><rect width="24" height="24" fill="#fff"/><path stroke="#000" stroke-width="6" stroke-linecap="round" d="M22 2 2 22"/></mask><g mask="url(#line)"><path fill="currentColor" d="M15.16 16.51c-.57.28-1.16-.2-1.16-.83v-.14c0-.43.28-.8.63-1.02a3 3 0 0 0 0-5.04c-.35-.23-.63-.6-.63-1.02v-.14c0-.63.59-1.1 1.16-.83a5 5 0 0 1 0 9.02Z"/><path fill="currentColor" d="M12 3a1 1 0 0 0-1-1h-.06a1 1 0 0 0-.74.32L5.92 7H3a1 1 0 0 0-1 1v8a1 1 0 0 0 1 1h2.92l4.28 4.68a1 1 0 0 0 .74.32H11a1 1 0 0 0 1-1V3ZM15.1 20.75c-.58.14-1.1-.33-1.1-.92v-.03c0-.5.37-.92.85-1.05a7 7 0 0 0 0-13.5A1.11 1.11 0 0 1 14 4.2v-.03c0-.6.52-1.06 1.1-.92a9 9 0 0 1 0 17.5Z"/></g><path stroke="currentColor" stroke-width="2" stroke-linecap="round" d="M22 2 2 22"/></svg>"##;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
   Solo,
   Groups,
   Settings,
}

/// What a control in the open tab does. `shown` is where its number is in `NUMBERS`.
#[derive(Clone)]
enum Act {
   Clear,
   Solo(Target),
   NameGroup,
   Delete(String),
   Volume { group: String, shown: usize },
   Member { group: String, user: u64 },
   Background { shown: usize },
   Friends,
   Reclick,
}

/// The open Solo Audio Control dialog.
struct Panel {
   _dialog: Mounted,
   root:    Node,
   body:    Node,
   tab:     Tab,
}

/// The open New Group dialog, with the person the group starts with.
struct Naming {
   _dialog: Mounted,
   user:    Option<u64>,
   name:    String,
}

struct Shown {
   node:     Node,
   _mounted: Mounted,
}

struct Who {
   name:   String,
   avatar: String,
}

thread_local! {
   static WANT: RefCell<Option<Target>> = const { RefCell::new(None) };
   static SAVED: RefCell<Vec<Group>> = const { RefCell::new(Vec::new()) };
   /// Whether each changed person was muted before, and their volume then.
   static TOUCHED: RefCell<BTreeMap<u64, (bool, u32)>> = const { RefCell::new(BTreeMap::new()) };
   /// The account's own voice channel, and the others in it.
   static MINE: Cell<Option<u64>> = const { Cell::new(None) };
   static PEERS: RefCell<BTreeSet<u64>> = const { RefCell::new(BTreeSet::new()) };
   static PEOPLE: RefCell<HashMap<u64, Who>> = RefCell::new(HashMap::new());
   static SOLO_ROWS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
   static GROUP_ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
   static HOOKS: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
   static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
   static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
   static NAMED: RefCell<Option<Naming>> = const { RefCell::new(None) };
   static ACTS: RefCell<HashMap<u32, Act>> = RefCell::new(HashMap::new());
   /// The numbers above sliders, so a drag changes them without drawing the tab again.
   static NUMBERS: RefCell<Vec<Node>> = const { RefCell::new(Vec::new()) };
   static NEXT_TAG: Cell<u32> = const { Cell::new(CONTROLS) };
   /// One change of people's sound at a time. DIRTY runs it once more after the current one.
   static BUSY: Cell<bool> = const { Cell::new(false) };
   static DIRTY: Cell<bool> = const { Cell::new(false) };
   static WAITING: Cell<bool> = const { Cell::new(false) };
   static STALE: Cell<bool> = const { Cell::new(false) };
}

fn read_groups(text: &str) -> Vec<Group> {
   let groups = Value::parse(text).map(|json| json.items()).unwrap_or_default();
   groups
      .iter()
      .filter_map(|group| {
         let users = group.get("userIds").map(|users| users.items()).unwrap_or_default();
         let volume = group.get("volume").and_then(|volume| volume.number());
         Some(Group {
            id:     group.get("id")?.text()?,
            name:   group.get("name")?.text()?,
            users:  users.iter().filter_map(|user| user.text()?.parse().ok()).collect(),
            volume: volume.and_then(|volume| logic::percent(&volume.to_string(), 200)).unwrap_or(100),
         })
      })
      .collect()
}

fn write_groups(groups: &[Group]) -> String {
   array(groups.iter().map(|group| {
      object([
         ("id", string(&group.id)),
         ("name", string(&group.name)),
         ("userIds", array(group.users.iter().map(|user| string(&user.to_string())))),
         ("volume", group.volume.to_string()),
      ])
   }))
}

fn load_groups(text: &str) {
   let groups = read_groups(text);
   if groups.is_empty() {
      SAVED.set(logic::defaults(now()));
      save_groups();
   } else {
      SAVED.set(groups);
   }
}

fn save_groups() {
   let text = SAVED.with_borrow(|groups| write_groups(groups));
   if Options::load().groups != text && !settings::set("groupsJson", &settings::Value::Text(text)) {
      toast("Solo Audio: could not save your groups");
   }
}

fn add_group(name: &str, user: Option<u64>) {
   let group = Group {
      id:     now().to_string(),
      name:   name.to_owned(),
      users:  user.into_iter().collect(),
      volume: 100,
   };
   SAVED.with_borrow_mut(|groups| groups.push(group));
   save_groups();
   group_row();
}

fn failed(err: &voice::VoiceError) {
   toast(match err {
      voice::VoiceError::NotConnected => "Solo Audio: join a voice channel first",
      voice::VoiceError::NotOnThisPlatform => "Solo Audio works in the desktop app only",
      _ => "Solo Audio: Discord's voice engine said no",
   });
}

fn keep_touched() {
   let text = TOUCHED.with_borrow(|touched| {
      let people = touched.iter().map(|(user, (muted, volume))| {
         object([
            ("user", string(&user.to_string())),
            ("muted", muted.to_string()),
            ("volume", volume.to_string()),
         ])
      });
      (!touched.is_empty()).then(|| array(people))
   });
   match text {
      None => storage::delete(TOUCHED_KEY),
      Some(text) => {
         if storage::set(TOUCHED_KEY, &text).is_err() {
            write(Level::Warn, "hc-solo-audio: could not keep who the solo changed");
         }
      },
   }
}

fn read_touched() -> BTreeMap<u64, (bool, u32)> {
   let mut touched = BTreeMap::new();
   if let Some(old) = storage::get(OLD_MUTED_KEY).and_then(|text| Value::parse(&text)) {
      let muted = old.items().into_iter().skip(1).filter_map(|user| user.text()?.parse().ok());
      touched.extend(muted.map(|user: u64| (user, (false, 100))));
      storage::delete(OLD_MUTED_KEY);
   }
   if let Some(kept) = storage::get(TOUCHED_KEY).and_then(|text| Value::parse(&text)) {
      touched.extend(kept.items().iter().filter_map(|person| {
         let volume = person.get("volume")?.unsigned().and_then(|volume| u32::try_from(volume).ok())?;
         Some((person.get("user")?.text()?.parse().ok()?, (person.get("muted")?.boolean()?, volume)))
      }));
   }
   touched
}

async fn set_sound(user: u64, muted: bool, volume: Option<u32>) -> Result<(), voice::VoiceError> {
   if let Some(volume) = volume
      && voice::local_volume(user).await? != volume
   {
      voice::set_local_volume(user, volume).await?;
   }
   if voice::local_mute(user).await? != muted {
      voice::set_local_mute(user, muted).await?;
   }
   Ok(())
}

/// Puts everyone the solo changed back to how they sounded. Whoever could not be put back stays
/// listed for the next try.
async fn restore() -> Result<(), voice::VoiceError> {
   let touched = TOUCHED.with_borrow(Clone::clone);
   if touched.is_empty() {
      return Ok(());
   }
   let mut result = Ok(());
   for (user, (muted, volume)) in touched {
      match set_sound(user, muted, Some(volume)).await {
         Ok(()) => {
            TOUCHED.with_borrow_mut(|touched| touched.remove(&user));
         },
         Err(err) => result = Err(err),
      }
   }
   keep_touched();
   result
}

fn text_of(cell: Column) -> Option<String> {
   match cell {
      Column::Text(text) => Some(text),
      _ => None,
   }
}

async fn friends() -> BTreeSet<u64> {
   let rows = sql(RELATIONSHIPS.to_owned(), Vec::new()).await.map(|rows| rows.rows);
   rows
      .unwrap_or_default()
      .into_iter()
      .filter_map(|row| Value::parse(&text_of(row.into_iter().next()?)?))
      .filter(|person| person.get("type").and_then(|kind| kind.unsigned()) == Some(1))
      .filter_map(|person| id(&person, "user_id").or_else(|| id(&person, "id")))
      .collect()
}

/// Reads who is in the account's own call.
async fn read_call() -> Result<(), voice::VoiceError> {
   let state = voice::state().await?;
   let channel = state.channel.filter(|_| state.connected);
   let people = if channel.is_some() { voice::participants(None).await? } else { Vec::new() };
   let me = current_user();
   MINE.set(channel);
   PEERS.set(people.iter().map(|person| person.user).filter(|&user| Some(user) != me).collect());
   Ok(())
}

async fn apply() -> Result<(), voice::VoiceError> {
   let Some(target) = WANT.with_borrow(Clone::clone) else {
      return restore().await;
   };
   read_call().await?;
   let options = Options::load();
   let friends = if options.friends { friends().await } else { BTreeSet::new() };
   let background = options.background();
   let mut result = Ok(());
   for user in PEERS.with_borrow(Clone::clone) {
      let friend = friends.contains(&user);
      let sound = SAVED.with_borrow(|groups| logic::sound(user, &target, groups, friend, background));
      if !TOUCHED.with_borrow(|touched| touched.contains_key(&user)) {
         let (Ok(muted), Ok(volume)) = (voice::local_mute(user).await, voice::local_volume(user).await) else {
            // Someone whose sound can't be read can't be put back either.
            continue;
         };
         TOUCHED.with_borrow_mut(|touched| touched.insert(user, (muted, volume)));
         keep_touched();
      }
      if let Err(err) = set_sound(user, sound.muted, sound.volume).await {
         result = Err(err);
      }
   }
   result
}

/// Makes the call sound like `WANT` says.
async fn sync() {
   if BUSY.replace(true) {
      DIRTY.set(true);
      return;
   }
   loop {
      DIRTY.set(false);
      if let Err(err) = apply().await {
         failed(&err);
      }
      if !DIRTY.get() {
         break;
      }
   }
   BUSY.set(false);
   place_button();
}

async fn refresh() {
   sync().await;
   redraw().await;
}

/// Syncs once, half a second after a burst of changes began. `draw` draws the tab again too, which
/// would take a slider away from under the drag that moved it.
async fn sync_soon(draw: bool) {
   if draw {
      STALE.set(true);
   }
   if WAITING.replace(true) {
      return;
   }
   sleep(500).await;
   WAITING.set(false);
   save_groups();
   sync().await;
   if STALE.replace(false) {
      redraw().await;
   }
}

async fn solo(target: Target) {
   let same = WANT.with_borrow(|want| want.as_ref() == Some(&target));
   WANT.set((!same || !Options::load().reclick).then_some(target));
   refresh().await;
}

fn look() -> Component {
   let soloing = WANT.with_borrow(Option::is_some);
   Component::Button(Button {
      label:    if soloing { "Solo Active" } else { "Solo Audio" }.to_owned(),
      icon:     Some(Icon::Svg(if soloing { ON } else { OFF }.to_owned())),
      // Danger in the account row is the red, dimmed look of a muted mic.
      style:    if soloing { ButtonStyle::Icon } else { ButtonStyle::Danger },
      active:   false,
      disabled: false,
   })
}

fn place_button() {
   if !Options::load().button {
      SHOWN.set(None);
      return;
   }
   let shown = SHOWN.with_borrow(|shown| {
      shown.as_ref().map(|shown| {
         let _ = shown.node.update(&look());
      })
   });
   if shown.is_some() {
      return;
   }
   let placed = Node::create(BUTTON, &look())
      .and_then(|node| mount(Slot::AccountActions.name(), &node).map(|mounted| (node, mounted)));
   match placed {
      Ok((node, mounted)) => SHOWN.set(Some(Shown { node, _mounted: mounted })),
      Err(err) => {
         write(Level::Info, &format!("hc-solo-audio: no account row button: {}", err.name()));
      },
   }
}

fn choice(label: String) -> Choice {
   Choice { label, icon: None, danger: false }
}

fn row(tag: u32, label: &str, children: Vec<Choice>) -> Option<Action> {
   let action = MenuAction { row: choice(label.to_owned()), priority: 0, conditional: true, children };
   add_menu_action(tag, MenuTarget::User, &action)
      .inspect_err(|err| write(Level::Info, &format!("hc-solo-audio: no menu row: {}", err.name())))
      .ok()
}

/// The Audio Groups rows for `user`: one for each group, then one for a new group.
fn group_choices(user: Option<u64>) -> Vec<Choice> {
   SAVED.with_borrow(|groups| {
      groups
         .iter()
         .map(|group| {
            let inside = user.is_some_and(|user| group.users.contains(&user));
            let what = if inside { "Remove from" } else { "Add to" };
            choice(format!("{what} {}", group.name))
         })
         .chain([choice("＋ New Group with this User".to_owned())])
         .collect()
   })
}

/// Puts the Audio Groups row up again, as its number of rows is fixed when it goes up.
fn group_row() {
   GROUP_ROW.set(None);
   GROUP_ROW.set(row(GROUPS, "Audio Groups", group_choices(None)));
}

async fn look_up(user: u64) {
   if PEOPLE.with_borrow(|people| people.contains_key(&user)) {
      return;
   }
   let Ok(found) = sql(PERSON.to_owned(), vec![format!("{user:020}")]).await else {
      return;
   };
   let mut cells = found.rows.into_iter().next().unwrap_or_default().into_iter().map(text_of);
   let Some(name) = cells.next().flatten() else {
      return;
   };
   let avatar = cells.next().flatten().map_or_else(
      || format!("https://cdn.discordapp.com/embed/avatars/{}.png", (user >> 22) % 6),
      |hash| format!("https://cdn.discordapp.com/avatars/{user}/{hash}.png?size=48"),
   );
   PEOPLE.with_borrow_mut(|people| people.insert(user, Who { name, avatar }));
}

fn name(user: u64) -> String {
   PEOPLE.with_borrow(|people| {
      people.get(&user).map_or_else(|| "Unknown User".to_owned(), |who| who.name.clone())
   })
}

fn control(act: Act) -> u32 {
   let tag = NEXT_TAG.get();
   NEXT_TAG.set(tag.checked_add(1).unwrap_or(CONTROLS));
   ACTS.with_borrow_mut(|acts| acts.insert(tag, act));
   tag
}

fn fill(component: &Component, children: &[Node]) -> Result<Node, UiError> {
   let node = Node::create(DIALOG, component)?;
   for child in children {
      node.insert(child, None);
   }
   Ok(node)
}

fn column(gap: Space, children: &[Node]) -> Result<Node, UiError> {
   fill(&Component::Column(Stack { gap, align: Align::Stretch, wrap: false }), children)
}

fn line(children: &[Node]) -> Result<Node, UiError> {
   fill(&Component::Row(Stack { gap: Space::Sm, align: Align::Center, wrap: false }), children)
}

fn words(value: impl Into<String>, style: TextStyle) -> Component {
   Component::Text(Text { value: value.into(), style, color: None })
}

fn text(value: impl Into<String>, style: TextStyle) -> Result<Node, UiError> {
   Node::create(DIALOG, &words(value, style))
}

fn button(tag: u32, label: &str, style: ButtonStyle) -> Result<Node, UiError> {
   Node::create(
      tag,
      &Component::Button(Button {
         label: label.to_owned(),
         icon: None,
         style,
         active: false,
         disabled: false,
      }),
   )
}

fn solo_button(target: Target) -> Result<Node, UiError> {
   let active = WANT.with_borrow(|want| want.as_ref() == Some(&target));
   let (label, style) =
      if active { ("✓ Active", ButtonStyle::Secondary) } else { ("Solo", ButtonStyle::Primary) };
   button(control(Act::Solo(target)), label, style)
}

fn switch(act: Act, label: &str, on: bool) -> Result<Node, UiError> {
   Node::create(control(act), &Component::Toggle(Toggle { label: label.to_owned(), on }))
}

fn picture(user: u64) -> Result<Node, UiError> {
   let url = PEOPLE.with_borrow(|people| people.get(&user).map(|who| who.avatar.clone()));
   let url = url.unwrap_or_else(|| "https://cdn.discordapp.com/embed/avatars/0.png".to_owned());
   Node::create(DIALOG, &Component::Image(Image { url, width: 24, height: 24 }))
}

/// A slider in steps of 5 with its number above it. `act` gets the place of that number.
fn slider(label: &str, value: u32, most: u16, act: impl FnOnce(usize) -> Act) -> Result<Node, UiError> {
   let number = text(format!("{label}: {value}%"), TextStyle::Body)?;
   let slider = Node::create_slider(
      control(act(NUMBERS.with_borrow(Vec::len))),
      &Slider {
         min:   0.0,
         max:   f32::from(most),
         step:  5.0,
         value: f32::from(u16::try_from(value).unwrap_or(most)),
         marks: Vec::new(),
      },
   )?;
   let both = column(Space::Xs, &[])?;
   both.insert(&number, None);
   both.insert(&slider, None);
   NUMBERS.with_borrow_mut(|numbers| numbers.push(number));
   Ok(both)
}

fn solo_tab() -> Result<Vec<Node>, UiError> {
   let groups = SAVED.with_borrow(Clone::clone);
   let target = WANT.with_borrow(Clone::clone);
   let soloed = match &target {
      None => "None".to_owned(),
      Some(Target::User(user)) => name(*user),
      Some(Target::Group(id)) => groups
         .iter()
         .find(|group| group.id == *id)
         .map_or_else(|| "Unknown Group".to_owned(), |group| group.name.clone()),
   };
   let mut status = vec![text(format!("Targeting: {soloed}"), TextStyle::Body)?];
   if target.is_some() {
      status.push(button(control(Act::Clear), "⏹ Clear", ButtonStyle::Danger)?);
   }
   let mut nodes = vec![
      text("Active Status", TextStyle::Label)?,
      line(&status)?,
      text("Channel Members", TextStyle::Label)?,
   ];
   let peers = PEERS.with_borrow(Clone::clone);
   if peers.is_empty() {
      nodes.push(text("Nobody else is in the call.", TextStyle::Muted)?);
   }
   for user in peers {
      let who = text(name(user), TextStyle::Body)?;
      nodes.push(line(&[solo_button(Target::User(user))?, picture(user)?, who])?);
   }
   nodes.push(text("Saved Groups", TextStyle::Label)?);
   if groups.is_empty() {
      nodes.push(text("No groups exist.", TextStyle::Muted)?);
   }
   for group in groups {
      let size = format!("{} members ({}%)", group.users.len(), group.volume);
      let about =
         column(Space::None, &[text(group.name, TextStyle::Body)?, text(size, TextStyle::Muted)?])?;
      nodes.push(line(&[solo_button(Target::Group(group.id))?, about])?);
   }
   Ok(nodes)
}

fn groups_tab() -> Result<Vec<Node>, UiError> {
   let peers = PEERS.with_borrow(Clone::clone);
   let new = button(control(Act::NameGroup), "+ New Group", ButtonStyle::Primary)?;
   let mut nodes = vec![line(&[text("Your Squads", TextStyle::Label)?, new])?];
   for group in SAVED.with_borrow(Clone::clone) {
      let id = group.id;
      nodes.push(Node::create(DIALOG, &Component::Divider)?);
      let delete = button(control(Act::Delete(id.clone())), "Delete", ButtonStyle::Danger)?;
      nodes.push(line(&[text(group.name, TextStyle::Heading)?, delete])?);
      nodes.push(slider("Group Volume", group.volume, 200, |shown| Act::Volume {
         group: id.clone(),
         shown,
      })?);
      nodes.push(text("Quick Add / Remove (Current Call)", TextStyle::Label)?);
      if peers.is_empty() {
         nodes.push(text("Join a call with others to add them.", TextStyle::Muted)?);
      }
      for &user in &peers {
         let act = Act::Member { group: id.clone(), user };
         nodes.push(line(&[picture(user)?, switch(act, &name(user), group.users.contains(&user))?])?);
      }
   }
   Ok(nodes)
}

fn settings_tab() -> Result<Vec<Node>, UiError> {
   let options = Options::load();
   let muted = |value: &str| text(value, TextStyle::Muted);
   Ok(vec![
      text("Volume Setup", TextStyle::Label)?,
      slider("Background Users Volume", options.background(), 100, |shown| Act::Background { shown })?,
      muted("The volume of users who are NOT being soloed. 0% means fully muted.")?,
      text("Preferences", TextStyle::Label)?,
      switch(Act::Friends, "Keep Friends Audible", options.friends)?,
      muted("Your friends' volume will not be lowered when you solo someone else.")?,
      switch(Act::Reclick, "Toggle Off on Re-click", options.reclick)?,
      muted("Clicking an active solo target again will disable soloing and restore all audio.")?,
   ])
}

fn body(tab: Tab) -> Result<Node, UiError> {
   ACTS.with_borrow_mut(HashMap::clear);
   NUMBERS.with_borrow_mut(Vec::clear);
   let nodes = match tab {
      Tab::Solo => solo_tab()?,
      Tab::Groups => groups_tab()?,
      Tab::Settings => settings_tab()?,
   };
   column(Space::Sm, &nodes)
}

/// Draws the open tab again.
async fn redraw() {
   if PANEL.with_borrow(Option::is_none) {
      return;
   }
   let mut people = PEERS.with_borrow(Clone::clone);
   if let Some(Target::User(user)) = WANT.with_borrow(Clone::clone) {
      people.insert(user);
   }
   for user in people {
      look_up(user).await;
   }
   let Some(tab) = PANEL.with_borrow(|panel| panel.as_ref().map(|panel| panel.tab)) else {
      return;
   };
   match body(tab) {
      Ok(body) => PANEL.with_borrow_mut(|panel| {
         if let Some(panel) = panel {
            panel.root.remove(&panel.body);
            panel.root.insert(&body, None);
            panel.body = body;
         }
      }),
      Err(err) => {
         write(Level::Warn, &format!("hc-solo-audio: could not draw the panel: {}", err.name()));
      },
   }
}

fn footer(tag: u32, label: &str) -> Result<Node, UiError> {
   let row = Component::Row(Stack { gap: Space::Sm, align: Align::End, wrap: false });
   fill(&row, &[button(tag, label, ButtonStyle::Primary)?])
}

fn open_panel() -> Result<(), UiError> {
   let entry =
      |value: &str, label: &str| SelectEntry { value: value.to_owned(), label: label.to_owned() };
   let tabs = Node::create_segmented(
      TABS,
      &Select {
         entries:  vec![
            entry("solo", "Solo Status"),
            entry("groups", "Manage Groups"),
            entry("settings", "Audio Settings"),
         ],
         selected: Some("solo".to_owned()),
      },
   )?;
   let body = body(Tab::Solo)?;
   let root = column(Space::Md, &[])?;
   root.insert(&tabs, None);
   root.insert(&body, None);
   let about =
      Dialog { title: "Solo Audio Control".to_owned(), subtitle: None, size: DialogSize::Medium };
   let dialog = open_dialog(&about, &root, Some(&footer(DONE, "Done")?))?;
   PANEL.set(Some(Panel { _dialog: dialog, root, body, tab: Tab::Solo }));
   Ok(())
}

fn ask_name(user: Option<u64>) -> Result<(), UiError> {
   let root = Node::create(
      NAMING,
      &Component::Column(Stack { gap: Space::Sm, align: Align::Stretch, wrap: false }),
   )?;
   let input = Component::Input(Input {
      initial:     String::new(),
      placeholder: "Enter new group name".to_owned(),
      style:       InputStyle::Plain,
      multiline:   false,
   });
   root.insert(&Node::create(NAMING_TEXT, &input)?, None);
   let about = Dialog { title: "New Group".to_owned(), subtitle: None, size: DialogSize::Small };
   let dialog = open_dialog(&about, &root, Some(&footer(NAMING_DONE, "Create")?))?;
   NAMED.set(Some(Naming { _dialog: dialog, user, name: String::new() }));
   Ok(())
}

async fn create_group() {
   let Some(naming) = NAMED.take() else {
      return;
   };
   let name = naming.name.trim();
   if !name.is_empty() {
      add_group(name, naming.user);
      redraw().await;
   }
}

fn say(result: Result<(), UiError>) {
   if let Err(err) = result {
      toast(&format!("Solo Audio: could not open that: {}", err.name()));
   }
}

fn number(shown: usize, text: String) {
   NUMBERS.with_borrow(|numbers| {
      if let Some(number) = numbers.get(shown) {
         let _ = number.update(&words(text, TextStyle::Body));
      }
   });
}

async fn put(group: &str, user: u64, inside: bool) {
   SAVED.with_borrow_mut(|groups| logic::place(groups, group, user, inside));
   save_groups();
   refresh().await;
}

async fn delete(id: String) {
   SAVED.with_borrow_mut(|groups| groups.retain(|group| group.id != id));
   save_groups();
   group_row();
   if WANT.with_borrow(|want| *want == Some(Target::Group(id))) {
      WANT.set(None);
   }
   refresh().await;
}

async fn press(act: Act) {
   match act {
      Act::Clear => {
         WANT.set(None);
         refresh().await;
      },
      Act::Solo(target) => solo(target).await,
      Act::NameGroup => say(ask_name(None)),
      Act::Delete(id) => delete(id).await,
      _ => {},
   }
}

async fn slide(act: Act, value: &str) {
   match act {
      Act::Volume { group: id, shown } => {
         let Some(volume) = logic::percent(value, 200) else {
            return;
         };
         SAVED.with_borrow_mut(|groups| {
            if let Some(group) = groups.iter_mut().find(|group| group.id == id) {
               group.volume = volume;
            }
         });
         number(shown, format!("Group Volume: {volume}%"));
      },
      Act::Background { shown } => {
         let Some(volume) = logic::percent(value, 100) else {
            return;
         };
         number(shown, format!("Background Users Volume: {volume}%"));
         settings::set("backgroundVolume", &settings::Value::Number(f64::from(volume)));
      },
      _ => return,
   }
   sync_soon(false).await;
}

async fn flip(act: Act, on: bool) {
   match act {
      Act::Member { group, user } => put(&group, user, on).await,
      Act::Friends => {
         settings::set("friendsOnly", &settings::Value::Switch(on));
         refresh().await;
      },
      Act::Reclick => {
         settings::set("unmuteOnDeselect", &settings::Value::Switch(on));
         redraw().await;
      },
      _ => {},
   }
}

fn id(json: &Value, field: &str) -> Option<u64> {
   let value = json.get(field)?;
   value.unsigned().or_else(|| value.text()?.parse().ok())
}

/// Follows who is in the account's own call. True when that changed.
fn moved(json: &Value) -> bool {
   let Some(user) = id(json, "user_id") else {
      return false;
   };
   let channel = id(json, "channel_id");
   if current_user() == Some(user) {
      return MINE.replace(channel) != channel;
   }
   PEERS.with_borrow_mut(|peers| {
      if channel.is_some() && channel == MINE.get() { peers.insert(user) } else { peers.remove(&user) }
   })
}

struct SoloAudio;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [voice, gateway],
   description: "A button near mute and deafen to solo people or groups in your call. It opens a full control panel, and people in your call get Solo Audio and Audio Groups in their menu",
   version: "0.3.0",
   author: "DavidHiFi",
)]
impl Plugin for SoloAudio {
   async fn init() -> Result<(), String> {
      load_groups(&Options::load().groups);
      let rows = [row(SOLO, "Solo Audio", Vec::new()), row(SOLOED, "✓ Solo Audio", Vec::new())];
      SOLO_ROWS.set(rows.into_iter().flatten().collect());
      group_row();
      let everywhere = Filter { channel: None, guild: None, author: None };
      match subscribe(VOICE, Event::VoiceStateUpdate.name(), everywhere) {
         Ok(hook) => HOOKS.set(vec![hook]),
         Err(err) => {
            write(Level::Info, &format!("hc-solo-audio: no voice state updates: {}", err.name()));
         },
      }
      place_button();
      let _ = read_call().await;
      // People a solo changed before a restart sound like they did again.
      TOUCHED.set(read_touched());
      if restore().await.is_err() {
         write(Level::Info, "hc-solo-audio: some people are put back once the voice engine answers");
      }
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      match key {
         OptionsKey::Button => place_button(),
         OptionsKey::Groups => {
            load_groups(&settings.groups);
            group_row();
            refresh().await;
         },
         OptionsKey::Friends | OptionsKey::Background => refresh().await,
         OptionsKey::Reclick => redraw().await,
      }
   }

   fn menu_action_visible(tag: u32, _target: MenuTarget, id: u64) -> bool {
      let here = MINE.get().is_some() && PEERS.with_borrow(|peers| peers.contains(&id));
      let soloed = WANT.with_borrow(|want| *want == Some(Target::User(id)));
      here
         && match tag {
            SOLO => !soloed,
            SOLOED => soloed,
            _ => true,
         }
   }

   fn menu_children(tag: u32, _target: MenuTarget, id: u64) -> Vec<Choice> {
      if tag == GROUPS { group_choices(Some(id)) } else { Vec::new() }
   }

   async fn menu_action(tag: u32, child: Option<u32>, _target: MenuTarget, id: u64) {
      match (tag, child) {
         (SOLO | SOLOED, _) => solo(Target::User(id)).await,
         (GROUPS, Some(child)) => {
            let group = SAVED.with_borrow(|groups| groups.get(child as usize).cloned());
            match group {
               Some(group) => put(&group.id, id, !group.users.contains(&id)).await,
               None => say(ask_name(Some(id))),
            }
         },
         _ => {},
      }
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      match (tag, event) {
         (BUTTON, UiEvent::Press) => {
            let _ = read_call().await;
            say(open_panel());
            redraw().await;
         },
         (DIALOG, UiEvent::Dismissed) | (DONE, UiEvent::Press) => {
            PANEL.set(None);
            ACTS.with_borrow_mut(HashMap::clear);
            NUMBERS.with_borrow_mut(Vec::clear);
         },
         (TABS, UiEvent::Input(value)) => {
            PANEL.with_borrow_mut(|panel| {
               if let Some(panel) = panel {
                  panel.tab = match value.as_str() {
                     "groups" => Tab::Groups,
                     "settings" => Tab::Settings,
                     _ => Tab::Solo,
                  };
               }
            });
            redraw().await;
         },
         (NAMING, UiEvent::Dismissed) => NAMED.set(None),
         (NAMING_TEXT, UiEvent::Input(value)) => NAMED.with_borrow_mut(|naming| {
            if let Some(naming) = naming {
               naming.name = value;
            }
         }),
         (NAMING_TEXT, UiEvent::Submit(_)) | (NAMING_DONE, UiEvent::Press) => create_group().await,
         (tag, event) if tag >= CONTROLS => {
            let Some(act) = ACTS.with_borrow(|acts| acts.get(&tag).cloned()) else {
               return;
            };
            match event {
               UiEvent::Press => press(act).await,
               UiEvent::Input(value) => slide(act, &value).await,
               UiEvent::Toggled(on) => flip(act, on).await,
               _ => {},
            }
         },
         _ => {},
      }
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      if tag != VOICE || !moved(&payload.json()) {
         return;
      }
      if MINE.get().is_none() {
         PEERS.with_borrow_mut(BTreeSet::clear);
      }
      let soloing = WANT.with_borrow(Option::is_some) || TOUCHED.with_borrow(|touched| !touched.is_empty());
      if soloing || PANEL.with_borrow(Option::is_some) {
         sync_soon(true).await;
      } else if PEERS.with_borrow(BTreeSet::is_empty) && MINE.get().is_some() {
         // The account just joined: the updates of people already there came long before.
         sleep(500).await;
         let _ = read_call().await;
      }
   }
}
