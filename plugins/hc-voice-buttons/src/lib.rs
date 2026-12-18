//! Voice Buttons (Equicord's VoiceButtons): buttons for the people in your call.
//!
//! Chat, mute and deafen icons sit on each person's row under a voice channel. The same
//! actions are on a person's right-click menu while you share a call with them, and
//! `/voicebuttons` lists the call in a box.

mod logic;

use std::{
   cell::RefCell,
   collections::{
      HashMap,
      HashSet,
   },
};

use exports::sunbird::plugin::{
   commands_handler::Outcome,
   ui_handler::Event,
};
use logic::{
   Kind,
   Look,
   Person,
   Press,
   ServerChange,
};
use sunbird::plugin::{
   commands::{
      Command,
      register,
   },
   discord::get,
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      defer,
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
   types::Place,
   ui::{
      Action,
      Align,
      Button,
      ButtonStyle,
      Choice,
      Component,
      Decorator,
      Dialog,
      DialogSize,
      Glyph,
      GlyphArt,
      MenuAction,
      MenuTarget,
      Mounted,
      Node,
      Piece,
      Rendered,
      Scroll,
      Space,
      Stack,
      Text,
      TextStyle,
      UiError,
      add_menu_action,
      choose,
      decorate,
      navigate,
      open_dialog,
      toast,
   },
   voice,
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum SelfButtons {
   #[choice(value = "display", label = "Display")]
   Display,
   #[choice(value = "hide", label = "Hide")]
   Hide,
   #[choice(value = "disable", label = "Disable")]
   Disable,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum NameShow {
   #[choice(value = "both", label = "Both")]
   Both,
   #[choice(value = "global", label = "Global Name")]
   Global,
   #[choice(value = "username", label = "Username")]
   Username,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum ButtonSide {
   #[choice(value = "left", label = "Left")]
   Left,
   #[choice(value = "right", label = "Right")]
   Right,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showChatButton",
      title = "Chat button",
      description = "Show the chat button on each person. It opens your DM with them, or your DMs on your own row",
      default = true
   )]
   show_chat:              bool,
   #[setting(
      key = "showMuteButton",
      title = "Mute button",
      description = "Show the mute button on each person",
      default = true
   )]
   show_mute:              bool,
   #[setting(
      key = "showDeafenButton",
      title = "Deafen button",
      description = "Show the deafen button on each person. Deafen for you mutes them and hides their camera on this device",
      default = true
   )]
   show_deafen:            bool,
   #[setting(
      key = "disableVideo",
      title = "Deafen hides their camera",
      description = "The deafen button also turns their camera off for you on this device",
      default = true
   )]
   disable_video:          bool,
   #[setting(
      key = "useServer",
      title = "Use server mute and deafen",
      description = "Use server mute and deafen instead of local when you have permission. Everyone notices",
      default = false
   )]
   use_server:             bool,
   #[setting(
      key = "serverSelf",
      title = "Use server mute and deafen on yourself",
      description = "With server mute and deafen on, your own buttons use it too",
      default = false
   )]
   server_self:            bool,
   #[setting(
      key = "showButtonsSelf",
      title = "Buttons on your own row",
      description = "Whether your own row has working buttons, no buttons, or greyed-out buttons",
      default = SelfButtons::Display
   )]
   show_self:              SelfButtons,
   #[setting(
      key = "whichNameToShow",
      title = "Which name to show",
      description = "Show each person's display name (global name), their username, or both",
      default = NameShow::Both
   )]
   which_name:             NameShow,
   #[setting(
      key = "buttonPosition",
      title = "Button side",
      description = "In /voicebuttons, whether the buttons come before the name (left) or after it (right). Under a voice channel they always end the row",
      default = ButtonSide::Left
   )]
   position:               ButtonSide,
}

const ROOT: u32 = 1;
const CLOSE: u32 = 2;
const REFRESH: u32 = 3;
const MENU_DM: u32 = 10;
const MENU_MUTE: u32 = 11;
const MENU_SERVER: u32 = 12;
const GATEWAY: u32 = 13;
const PERSON: u32 = 14;
const LOOK: u32 = 15;
const AUDIO: u32 = 16;

/// The end of a person's row under a voice channel. Only a Sunbird with the voice row hook
/// has it.
const VOICE_USER: &str = "voice-user";
/// Colours of the icons: at rest, muted or deafened, and greyed out.
const REST: u32 = 0xFFA6_ADC8;
const CUT: u32 = 0xFFF3_8BA8;
const DIM: u32 = 0xFF58_5B70;

struct Row {
   user:   u64,
   is_me:  bool,
   name:   Node,
   mute:   Option<Node>,
   deafen: Option<Node>,
}

/// Where someone sits.
#[derive(Clone, Copy)]
struct Seat {
   channel: u64,
   guild:   Option<u64>,
}

#[derive(Default)]
struct State {
   command:     Option<Command>,
   dialog:      Option<Mounted>,
   rows:        Vec<Row>,
   menu_rows:   Vec<Action>,
   hooks:       Vec<Subscription>,
   /// The server the listed call is in, none in a DM or group call.
   guild:       Option<u64>,
   /// (username, global name) already looked up, by user id.
   known:       HashMap<u64, (String, String)>,
   /// Counts the boxes opened, so a name lookup for an old box drops its answer.
   opened:      u32,
   /// Who is in which voice channel, from voice state events, for the menu rows.
   in_call:     HashMap<u64, Seat>,
   my_channel:  Option<u64>,
   my_guild:    Option<u64>,
   /// The icons on the voice rows.
   icons:       Option<Decorator>,
   /// How each person drawn so far stands, by user id.
   looks:       HashMap<u64, Look>,
   /// Your own (self mute, self deafen) as the server last listed it, which is what others see.
   my_listed:   Option<(bool, bool)>,
   /// Servers that said no to a server mute, where the buttons work on this device instead.
   refused:     HashSet<u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn log(text: &str) {
   write(Level::Warn, &format!("voice-buttons: {text}"));
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack { gap, align, wrap: false }
}

fn button(label: &str, style: ButtonStyle, disabled: bool) -> Component {
   Component::Button(Button {
      label: label.to_owned(),
      icon: None,
      style,
      active: false,
      disabled,
   })
}

fn text(value: String, style: TextStyle) -> Component {
   Component::Text(Text { value, style, color: None })
}

fn why(err: &voice::VoiceError) -> &'static str {
   match err {
      voice::VoiceError::NotConnected => "join a voice channel or call first",
      voice::VoiceError::NotOnThisPlatform => "this needs the desktop app",
      voice::VoiceError::BadArgument => "Discord's voice engine didn't take that",
      voice::VoiceError::Failed => "Discord's voice engine failed",
   }
}

fn name_show(options: &Options) -> logic::NameShow {
   match options.which_name {
      NameShow::Both => logic::NameShow::Both,
      NameShow::Global => logic::NameShow::Global,
      NameShow::Username => logic::NameShow::Username,
   }
}

/// A person's shown name, from what is already known about them when it is.
fn known_name(user: u64, show: logic::NameShow) -> Option<String> {
   STATE.with_borrow(|state| {
      state.known.get(&user).map(|(username, global)| {
         logic::display_name(username, Some(global.as_str()), show)
      })
   })
}

/// A person's shown name, looking their username and global name up once.
async fn lookup(user: u64, show: logic::NameShow) -> Option<String> {
   if let Some(name) = known_name(user, show) {
      return Some(name);
   }
   let reply = get(format!("/users/{user}")).await.ok().filter(|reply| reply.status == 200)?;
   let json = Value::parse(&reply.body)?;
   let username = json.get("username")?.text()?;
   let global = json.get("global_name").and_then(|name| name.text()).unwrap_or_default();
   STATE.with_borrow_mut(|state| state.known.insert(user, (username.clone(), global.clone())));
   Some(logic::display_name(&username, Some(global.as_str()), show))
}

fn mute_button_label(is_me: bool, muted: bool) -> String {
   if is_me {
      if muted { "Unmute me".to_owned() } else { "Mute me".to_owned() }
   } else {
      logic::mute_label(muted).to_owned()
   }
}

fn deafen_button_label(is_me: bool, deafened: bool) -> String {
   if is_me {
      if deafened { "Undeafen me".to_owned() } else { "Deafen me".to_owned() }
   } else {
      logic::deafen_label(deafened).to_owned()
   }
}

/// What one row in the box is drawn with.
#[derive(Clone, Copy)]
struct RowSpec<'a> {
   options:  &'a Options,
   is_me:    bool,
   server:   bool,
   disabled: bool,
}

/// The server the buttons act on for this person, none when they act on this device.
fn on_server(options: &Options, user: u64) -> Option<u64> {
   if !options.use_server || (Some(user) == current_user() && !options.server_self) {
      return None;
   }
   STATE.with_borrow(|state| {
      let guild = state.in_call.get(&user)?.guild?;
      (!state.refused.contains(&guild)).then_some(guild)
   })
}

/// Whether `user` counts as muted and as deafened for the buttons.
fn standing(options: &Options, user: u64) -> (bool, bool) {
   let server = on_server(options, user).is_some();
   let me = Some(user) == current_user();
   STATE.with_borrow(|state| {
      state
         .looks
         .get(&user)
         .copied()
         .unwrap_or_default()
         .standing(me, server, options.disable_video)
   })
}

/// Changes what is known about `user`, and redraws them when that changed anything.
fn relook(user: u64, change: impl FnOnce(&mut Look)) {
   let changed = STATE.with_borrow_mut(|state| {
      let look = state.looks.entry(user).or_default();
      let before = *look;
      change(look);
      *look != before
   });
   if changed {
      redraw(user);
   }
}

fn redraw(user: u64) {
   STATE.with_borrow(|state| {
      if let Some(icons) = &state.icons {
         icons.invalidate(Some(user));
      }
   });
   refresh_labels(user);
}

/// Asks the voice engine how `user` stands on this device.
async fn look_at(user: u64) {
   if Some(user) == current_user() {
      let listed = match STATE.with_borrow(|state| state.my_listed) {
         Some(listed) => Some(listed),
         None => ask_listed(user).await,
      };
      let local = match listed {
         Some(_) => None,
         None => voice::state().await.ok().map(|now| (now.self_mute, now.self_deaf)),
      };
      if let Some((self_mute, self_deaf)) = logic::own_standing(listed, local) {
         relook(user, |look| {
            look.self_mute = self_mute;
            look.self_deaf = self_deaf;
         });
      }
      return;
   }
   let muted = voice::local_mute(user).await;
   let video_off = voice::local_video_off(user).await;
   relook(user, |look| {
      look.muted = muted.unwrap_or(look.muted);
      look.video_off = video_off.unwrap_or(look.video_off);
   });
}

fn row_for(person: &Person, n: usize, spec: &RowSpec<'_>) -> Result<(Node, Row), UiError> {
   let RowSpec { options, is_me, server, disabled } = *spec;
   let row = Node::create(ROOT, &Component::Row(stack(Space::Md, Align::Center)))?;
   let name = Node::create(logic::NAME_BASE + n as u32, &text(logic::line(person), TextStyle::Body))?;
   let (muted, deafened) = standing(options, person.user);
   // (tag, label, which handle to keep: 0 none, 1 mute, 2 deafen)
   let mut buttons: Vec<(u32, String, u8)> = Vec::new();
   if options.show_chat {
      let label = if is_me { "My DMs" } else { "Open DM" };
      buttons.push((logic::DM_BASE + n as u32, label.to_owned(), 0));
   }
   if options.show_mute {
      buttons.push((
         logic::MUTE_BASE + n as u32,
         mute_button_label(is_me, muted),
         1,
      ));
   }
   if options.show_deafen {
      buttons.push((
         logic::DEAFEN_BASE + n as u32,
         deafen_button_label(is_me, deafened),
         2,
      ));
   }
   if server {
      buttons.push((logic::SERVER_BASE + n as u32, "Server".to_owned(), 0));
   }
   let mut mute: Option<Node> = None;
   let mut deafen: Option<Node> = None;
   if options.position == ButtonSide::Right {
      row.insert(&name, None);
   }
   for (tag, label, keep) in buttons {
      let node = Node::create(tag, &button(&label, ButtonStyle::Secondary, disabled))?;
      row.insert(&node, None);
      match keep {
         1 => mute = Some(node),
         2 => deafen = Some(node),
         _ => {},
      }
   }
   if options.position == ButtonSide::Left {
      row.insert(&name, None);
   }
   Ok((row, Row { user: person.user, is_me, name, mute, deafen }))
}

/// Opens the box for `people`, with how many more there were.
async fn open(people: Vec<Person>, hidden: usize, guild: Option<u64>) -> Result<(), UiError> {
   let options = Options::load();
   let me = current_user();
   for person in &people {
      look_at(person.user).await;
   }
   let root = Node::create(ROOT, &Component::Column(stack(Space::Md, Align::Stretch)))?;
   let list = Node::create(ROOT, &Component::Scroll(Scroll { max_height: Some(480), columns: 1 }))?;
   let mut rows = Vec::with_capacity(people.len());
   let mut shown = Vec::new();
   for (n, person) in people.iter().enumerate() {
      let is_me = Some(person.user) == me;
      let disabled = is_me && options.show_self == SelfButtons::Disable;
      let spec = RowSpec {
         options: &options,
         is_me,
         server: guild.is_some(),
         disabled,
      };
      let (row, kept) = row_for(person, n, &spec)?;
      list.insert(&row, None);
      rows.push(kept);
      shown.push(person.clone());
   }
   if people.is_empty() {
      list.insert(&Node::create(ROOT, &text("Nobody else is in your call.".to_owned(), TextStyle::Muted))?, None);
   }
   root.insert(&list, None);
   let footer = Node::create(ROOT, &Component::Row(stack(Space::Sm, Align::End)))?;
   footer.insert(&Node::create(REFRESH, &button("Refresh", ButtonStyle::Secondary, false))?, None);
   footer.insert(&Node::create(CLOSE, &button("Close", ButtonStyle::Primary, false))?, None);
   let dialog = Dialog {
      title:    logic::title(people.len() + hidden),
      subtitle: Some(logic::subtitle(hidden)),
      size:     DialogSize::Medium,
   };
   let mounted = open_dialog(&dialog, &root, Some(&footer))?;
   let opened = STATE.with_borrow_mut(|state| {
      state.dialog = Some(mounted);
      state.rows = rows;
      state.guild = guild;
      state.opened += 1;
      state.opened
   });
   name_rows(&shown, opened).await;
   Ok(())
}

/// Swaps each row's placeholder name for the real one as it is looked up.
async fn name_rows(people: &[Person], opened: u32) {
   let show = name_show(&Options::load());
   for (n, person) in people.iter().enumerate() {
      if STATE.with_borrow(|state| state.opened != opened) {
         return;
      }
      let Some(name) = lookup(person.user, show).await else { continue };
      STATE.with_borrow(|state| {
         if state.opened == opened
            && let Some(row) = state.rows.get(n)
         {
            let named = Person { name, ..person.clone() };
            let _ = row.name.update(&text(logic::line(&named), TextStyle::Body));
         }
      });
   }
}

async fn show() -> Option<String> {
   let options = Options::load();
   let show = name_show(&options);
   let people = match voice::participants(None).await {
      Ok(people) => people,
      Err(err) => return Some(format!("Voice Buttons: {}.", why(&err))),
   };
   let guild = voice::state().await.ok().and_then(|state| state.guild);
   let people = people
      .into_iter()
      .map(|person| Person {
         user:      person.user,
         name:      known_name(person.user, show)
            .unwrap_or_else(|| logic::placeholder(person.user)),
         speaking:  person.speaking,
         muted:     person.muted,
         deafened:  person.deafened,
         video:     person.video,
         streaming: person.streaming,
      })
      .collect();
   let include_self = options.show_self != SelfButtons::Hide;
   let (people, hidden) = logic::rows(people, current_user(), include_self);
   // The old box goes first, so two are never up at once.
   STATE.with_borrow_mut(|state| {
      state.dialog = None;
      state.rows.clear();
   });
   open(people, hidden, guild).await.err().map(|err| format!("Voice Buttons: could not open the box ({}).", err.name()))
}

/// Opens the DM with `user` and shows it.
async fn open_dm(user: u64) -> Result<(), String> {
   let reply = send(Write {
      method: WriteMethod::Post,
      path:   "/users/@me/channels".to_owned(),
      body:   Some(logic::dm_body(user)),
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

/// Puts `user`'s labels right in the open box.
fn refresh_labels(user: u64) {
   if STATE.with_borrow(|state| state.rows.is_empty()) {
      return;
   }
   let (muted, deafened) = standing(&Options::load(), user);
   STATE.with_borrow(|state| {
      for row in state.rows.iter().filter(|row| row.user == user) {
         if let Some(mute) = &row.mute {
            let label = mute_button_label(row.is_me, muted);
            let _ = mute.update(&button(&label, ButtonStyle::Secondary, false));
         }
         if let Some(deafen) = &row.deafen {
            let label = deafen_button_label(row.is_me, deafened);
            let _ = deafen.update(&button(&label, ButtonStyle::Secondary, false));
         }
      }
   });
}

/// Opens the newest DM, which shows the DM list beside it. Plugins can only go to a channel,
/// not to the friends page.
async fn open_dms() -> Result<(), String> {
   let rows = sql(
      "SELECT json_extract(CAST(v AS TEXT), '$.id') FROM channels \
       WHERE json_extract(CAST(v AS TEXT), '$.type') IN (1, 3) \
       ORDER BY CAST(json_extract(CAST(v AS TEXT), '$.last_message_id') AS INTEGER) DESC LIMIT 1"
         .to_owned(),
      Vec::new(),
   )
   .await
   .map_err(|_| "Discord's channel list could not be read".to_owned())?;
   let channel = match rows.rows.first().and_then(|row| row.first()) {
      Some(Cell::Text(id)) => id.parse().ok(),
      Some(Cell::Integer(id)) => u64::try_from(*id).ok(),
      _ => None,
   }
   .ok_or("you have no DMs yet")?;
   navigate(None, channel, None).map_err(|err| format!("could not show it ({})", err.name()))
}

/// What the chat button does.
async fn press_chat(user: u64) {
   let done = if Some(user) == current_user() { open_dms().await } else { open_dm(user).await };
   if let Err(err) = done {
      toast(&format!("Voice Buttons: could not open the DM ({err})."));
   }
}

/// What the mute and deafen buttons do: the server's mute where you may and want to, else the
/// one on this device.
async fn press_voice(user: u64, kind: Kind) {
   let options = Options::load();
   if let Some(guild) = on_server(&options, user) {
      match toggle_server(guild, user, kind).await {
         Ok(()) => return,
         Err(Refusal::NotAllowed) => {
            STATE.with_borrow_mut(|state| state.refused.insert(guild));
            redraw(user);
         },
         Err(Refusal::Other(err)) => {
            toast(&format!("Voice Buttons: {err}."));
            return;
         },
      }
   }
   look_at(user).await;
   let (muted, deafened) = standing(&options, user);
   let done = match (Some(user) == current_user(), kind) {
      (true, Kind::Deafen) => voice::set_self_deaf(!deafened).await,
      (true, _) => voice::set_self_mute(!muted).await,
      (false, Kind::Deafen) => {
         // The original goes by the mute alone here, so someone already muted is let go.
         let done = voice::set_local_mute(user, !muted).await;
         if done.is_ok()
            && options.disable_video
            && let Err(err) = voice::set_local_video_off(user, !muted).await
         {
            log(&format!("could not change their camera: {}", why(&err)));
         }
         done
      },
      (false, _) => voice::set_local_mute(user, !muted).await,
   };
   if let Err(err) = done {
      toast(&format!("Voice Buttons: {}.", why(&err)));
   }
   look_at(user).await;
}

/// Why a server mute or deafen did not happen.
enum Refusal {
   /// You lack the permission there.
   NotAllowed,
   Other(String),
}

/// Flips the server mute or deafen of `user`.
async fn toggle_server(guild: u64, user: u64, kind: Kind) -> Result<(), Refusal> {
   let known = STATE.with_borrow(|state| state.looks.get(&user).and_then(|look| look.server));
   let (muted, deafened) = match known {
      Some(known) => known,
      None => server_seat(guild, user).await.map_err(Refusal::Other)?,
   };
   let change = if kind == Kind::Deafen {
      ServerChange::Deafen(!deafened)
   } else {
      ServerChange::Mute(!muted)
   };
   match change_member(guild, user, change).await.map_err(Refusal::Other)? {
      0..300 => Ok(()),
      403 => Err(Refusal::NotAllowed),
      status => Err(Refusal::Other(logic::refusal(status))),
   }
}

/// Whether the server has muted and deafened `user`, from Discord.
async fn server_seat(guild: u64, user: u64) -> Result<(bool, bool), String> {
   let reply = get(format!("/guilds/{guild}/voice-states/{user}")).await.map_err(|err| err.name().to_owned())?;
   if reply.status != 200 {
      return Err(logic::refusal(reply.status));
   }
   let seat = Value::parse(&reply.body).ok_or("Discord's answer was not readable")?;
   let flag = |key: &str| seat.get(key).and_then(|on| on.boolean());
   flag("mute").zip(flag("deaf")).ok_or_else(|| "Discord did not say if they are muted".to_owned())
}

/// Your own (self mute, self deafen) as the server lists it, asked once when nothing has been
/// heard yet, as after this plugin loads mid-call. Kept unless a voice state event got in first.
async fn ask_listed(me: u64) -> Option<(bool, bool)> {
   // The row can be drawn before the seats are seeded, so the guild is asked for when not known.
   let guild = match STATE.with_borrow(|state| state.my_guild) {
      Some(guild) => guild,
      None => voice::state().await.ok()?.guild?,
   };
   let reply = match get(format!("/guilds/{guild}/voice-states/{me}")).await {
      Ok(reply) if reply.status == 200 => reply,
      Ok(reply) => {
         log(&format!("your voice state could not be read ({})", logic::refusal(reply.status)));
         return None;
      },
      Err(err) => {
         log(&format!("your voice state could not be read ({})", err.name()));
         return None;
      },
   };
   let seat = Value::parse(&reply.body)?;
   let flag = |key: &str| seat.get(key).and_then(|on| on.boolean());
   let asked = flag("self_mute").zip(flag("self_deaf"))?;
   Some(STATE.with_borrow_mut(|state| *state.my_listed.get_or_insert(asked)))
}

/// Sends one server mute or deafen change and gives back Discord's status.
async fn change_member(guild: u64, user: u64, change: ServerChange) -> Result<u16, String> {
   send(Write {
      method: WriteMethod::Patch,
      path:   format!("/guilds/{guild}/members/{user}"),
      body:   Some(change.body()),
   })
   .await
   .map(|reply| reply.status)
   .map_err(|err| err.name().to_owned())
}

/// Asks whether to server mute or deafen `user`, then does it. What to offer comes from
/// Discord, since the voice engine's "muted" mixes a server mute with the person's own.
async fn server_change_for(user: u64, guild: u64) -> Result<(), String> {
   let options = Options::load();
   let (muted, deafened) = server_seat(guild, user).await?;
   let offered = ServerChange::offered(muted, deafened);
   let choices = offered
      .iter()
      .map(|change| Choice { label: change.label().to_owned(), icon: None, danger: false })
      .collect();
   let name = lookup(user, name_show(&options)).await.unwrap_or_else(|| logic::placeholder(user));
   let picked = choose(Some(name), Some("Everyone in the call notices this.".to_owned()), choices).await;
   let Some(change) = picked.and_then(|index| offered.get(index as usize)).copied() else {
      return Ok(());
   };
   let status = change_member(guild, user, change).await?;
   if status >= 300 {
      return Err(logic::refusal(status));
   }
   toast(&format!("Done: {}", change.label()));
   Ok(())
}

fn snowflake(value: Option<Value>) -> Option<u64> {
   value.and_then(|value| value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned()))
}

/// Keeps `in_call`, my own seat and the mutes from one voice state entry.
fn apply_voice_entry(entry: &Value) {
   let Some(user) = snowflake(entry.get("user_id")) else { return };
   let seat = snowflake(entry.get("channel_id"))
      .map(|channel| Seat { channel, guild: snowflake(entry.get("guild_id")) });
   let me = Some(user) == current_user();
   let flag = |key: &str| entry.get(key).and_then(|on| on.boolean());
   STATE.with_borrow_mut(|state| {
      if me {
         state.my_channel = seat.map(|seat| seat.channel);
         state.my_guild = seat.and_then(|seat| seat.guild);
         state.my_listed = logic::listed_after(
            state.my_listed,
            seat.is_some(),
            flag("self_mute"),
            flag("self_deaf"),
         );
      }
      match seat {
         Some(seat) => {
            state.in_call.insert(user, seat);
         },
         None => {
            state.in_call.remove(&user);
            state.looks.remove(&user);
         },
      }
   });
   // Only people whose row was drawn are kept track of.
   if seat.is_none() || !STATE.with_borrow(|state| state.looks.contains_key(&user)) {
      return;
   }
   relook(user, |look| {
      look.server = flag("mute").zip(flag("deaf"));
      look.self_mute = flag("self_mute").unwrap_or(look.self_mute);
      look.self_deaf = flag("self_deaf").unwrap_or(look.self_deaf);
   });
}

/// Fills the seat cache from the voice engine, for seats that were already taken
/// before this plugin was turned on.
async fn seed_seats() {
   let Ok(state) = voice::state().await else { return };
   let guild = state.guild;
   STATE.with_borrow_mut(|seat| {
      seat.my_channel = state.channel;
      seat.my_guild = state.guild;
   });
   if let Ok(people) = voice::participants(None).await
      && let Some(channel) = state.channel
   {
      STATE.with_borrow_mut(|state| {
         for person in people {
            state.in_call.insert(person.user, Seat { channel, guild });
         }
      });
   }
}

fn menu_row(label: &str, children: Vec<Choice>) -> MenuAction {
   MenuAction {
      row:         Choice { label: label.to_owned(), icon: None, danger: false },
      priority:    0,
      conditional: true,
      children,
   }
}

/// (Re)puts the person's-menu rows up, the old handles going first.
fn sync_menu() {
   STATE.with_borrow_mut(|state| state.menu_rows.clear());
   let mute_children = vec![
      Choice { label: "Mute for me".to_owned(), icon: None, danger: false },
      Choice { label: "Unmute for me".to_owned(), icon: None, danger: false },
   ];
   let rows = [
      (MENU_DM, menu_row("Open DM", Vec::new())),
      (MENU_MUTE, menu_row("Mute for me…", mute_children)),
      (MENU_SERVER, menu_row("Server mute or deafen…", Vec::new())),
   ];
   let mut added = Vec::new();
   for (tag, row) in rows {
      match add_menu_action(tag, MenuTarget::User, &row) {
         Ok(action) => added.push(action),
         Err(err) => log(&format!("menu row {tag}: {}", err.name())),
      }
   }
   STATE.with_borrow_mut(|state| state.menu_rows = added);
}

/// Who row `n` of the open box is.
fn listed(n: usize) -> Option<u64> {
   STATE.with_borrow(|state| state.rows.get(n).map(|row| row.user))
}

struct VoiceButtons;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [voice, gateway, discord_read, discord_write],
   enabled: false,
   warning: "The buttons act only when you press them. Server mute and deafen apply to everyone, if you may do that there.",
   description: "Voice Buttons: quickly DM, mute and deafen anyone from their row under a voice channel",
   version: "0.3.2",
   author: "Halo (from Equicord's VoiceButtons)",
)]
impl Plugin for VoiceButtons {
   async fn init() -> Result<(), String> {
      let none = || Filter { channel: None, guild: None, author: None };
      let first = subscribe(GATEWAY, sunbird_sdk::Event::VoiceStateUpdate.name(), none())
         .map_err(|err| format!("VOICE_STATE_UPDATE: {}", err.name()))?;
      let second = subscribe(GATEWAY, sunbird_sdk::Event::VoiceStateUpdateBatch.name(), none())
         .map_err(|err| format!("VOICE_STATE_UPDATE_BATCH: {}", err.name()))?;
      // A mute made in Discord's own menu shows up as a settings change.
      let audio = subscribe(AUDIO, "USER_SETTINGS_PROTO_UPDATE", none())
         .map_err(|err| format!("USER_SETTINGS_PROTO_UPDATE: {}", err.name()))?;
      let icons = match decorate(PERSON, VOICE_USER, 10) {
         Ok(icons) => {
            if let Err(err) = icons.take_presses() {
               log(&format!("the icons can't be pressed: {}", err.name()));
            }
            Some(icons)
         },
         Err(err) => {
            log(&format!("no icons on voice rows: {}", err.name()));
            None
         },
      };
      STATE.with_borrow_mut(|state| {
         state.hooks = vec![first, second, audio];
         state.icons = icons;
      });
      sync_menu();
      seed_seats().await;
      let command = register(0, "voicebuttons", "List the people in your call, with a DM, mute and deafen button on each", None)
         .map_err(|err| format!("/voicebuttons: {err:?}"))?;
      STATE.with_borrow_mut(|state| state.command = Some(command));
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _settings: Options) {
      sync_menu();
      STATE.with_borrow(|state| {
         if let Some(icons) = &state.icons {
            icons.invalidate(None);
         }
      });
   }

   /// Looks up someone drawn for the first time.
   async fn deferred(_tag: u32, user: u64) {
      look_at(user).await;
   }

   fn render(tag: u32, user: u64) -> Option<Rendered> {
      if tag != PERSON {
         return None;
      }
      let options = Options::load();
      let me = Some(user) == current_user();
      if me && options.show_self == SelfButtons::Hide {
         return None;
      }
      let new = STATE.with_borrow_mut(|state| {
         let new = !state.looks.contains_key(&user);
         state.looks.entry(user).or_default();
         new
      });
      if new {
         defer(LOOK, user);
      }
      let (muted, deafened) = standing(&options, user);
      let dim = me && options.show_self == SelfButtons::Disable;
      let icons: Vec<Glyph> = logic::shown(options.show_chat, options.show_mute, options.show_deafen)
         .into_iter()
         .map(|kind| {
            let cut = match kind {
               Kind::Chat => false,
               Kind::Mute => muted,
               Kind::Deafen => deafened,
            };
            let color = if dim {
               DIM
            } else if cut {
               CUT
            } else {
               REST
            };
            Glyph { art: GlyphArt::Svg(logic::icon(kind, cut)), color: Some(color), uri: None }
         })
         .collect();
      (!icons.is_empty()).then(|| {
         Rendered { pieces: vec![Piece { text: String::new(), color: None, icons }], tint: None }
      })
   }

   async fn decoration_press(_tag: u32, user: u64, icon: u32) {
      let options = Options::load();
      if Some(user) == current_user() && options.show_self != SelfButtons::Display {
         return;
      }
      let shown = logic::shown(options.show_chat, options.show_mute, options.show_deafen);
      match shown.get(icon as usize) {
         Some(Kind::Chat) => press_chat(user).await,
         Some(kind) => press_voice(user, *kind).await,
         None => {},
      }
   }

   async fn account_switched(_user: u64) {
      STATE.with_borrow_mut(|state| {
         state.in_call.clear();
         state.my_channel = None;
         state.my_guild = None;
         state.known.clear();
         state.looks.clear();
         state.my_listed = None;
         state.refused.clear();
      });
      seed_seats().await;
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      if tag == AUDIO {
         let people: Vec<u64> = STATE.with_borrow(|state| state.looks.keys().copied().collect());
         for user in people {
            look_at(user).await;
         }
         return;
      }
      let json = payload.json();
      match json.get("voice_states").map(|list| list.items()) {
         Some(entries) => {
            for entry in &entries {
               apply_voice_entry(entry);
            }
         },
         None => apply_voice_entry(&json),
      }
   }

   fn menu_action_visible(tag: u32, _target: MenuTarget, user: u64) -> bool {
      let options = Options::load();
      if Some(user) == current_user() {
         return false;
      }
      STATE.with_borrow(|state| {
         let Some(seat) = state.in_call.get(&user) else { return false };
         if state.my_channel != Some(seat.channel) {
            return false;
         }
         match tag {
            MENU_DM => options.show_chat,
            MENU_MUTE => options.show_mute,
            MENU_SERVER => options.use_server && (options.show_mute || options.show_deafen),
            _ => false,
         }
      })
   }

   async fn menu_action(tag: u32, child: Option<u32>, _target: MenuTarget, user: u64) {
      match tag {
         MENU_DM => press_chat(user).await,
         MENU_MUTE => {
            let want = match child {
               Some(0) => Some(true),
               Some(1) => Some(false),
               _ => None,
            };
            let muted = match want {
               Some(muted) => Some(muted),
               None => voice::local_mute(user).await.ok().map(|now| !now),
            };
            if let Some(muted) = muted
               && let Err(err) = voice::set_local_mute(user, muted).await
            {
               toast(&format!("Voice Buttons: {}.", why(&err)));
            }
            look_at(user).await;
         },
         MENU_SERVER => {
            let guild = voice::state().await.ok().and_then(|state| state.guild)
               .or_else(|| STATE.with_borrow(|state| state.my_guild));
            match guild {
               Some(guild) => {
                  if let Err(err) = server_change_for(user, guild).await {
                     toast(&format!("Voice Buttons: {err}."));
                  }
               },
               None => toast("Voice Buttons: join a server call first."),
            }
         },
         _ => {},
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      match (tag, event) {
         (CLOSE, Event::Press) | (ROOT, Event::Dismissed) => STATE.with_borrow_mut(|state| {
            state.dialog = None;
            state.rows.clear();
            state.opened += 1;
         }),
         (REFRESH, Event::Press) => {
            if let Some(problem) = show().await {
               toast(&problem);
            }
         },
         (tag, Event::Press) => match logic::press(tag) {
            Some(Press::Dm(n)) => {
               if let Some(user) = listed(n) {
                  press_chat(user).await;
               }
            },
            Some(Press::Mute(n)) => {
               if let Some(user) = listed(n) {
                  press_voice(user, Kind::Mute).await;
               }
            },
            Some(Press::Deafen(n)) => {
               if let Some(user) = listed(n) {
                  press_voice(user, Kind::Deafen).await;
               }
            },
            Some(Press::Server(n)) => {
               let target = STATE.with_borrow(|state| {
                  Some((state.rows.get(n)?.user, state.guild?))
               });
               if let Some((user, guild)) = target
                  && let Err(err) = server_change_for(user, guild).await
               {
                  toast(&format!("Voice Buttons: {err}."));
               }
            },
            None => {},
         },
         _ => {},
      }
   }

   async fn command(_tag: u32, _args: String, _place: Place) -> Outcome {
      show().await.map_or(Outcome::None, Outcome::Reply)
   }
}
