//! Voice Buttons (Equicord's VoiceButtons): buttons for the people in your call.
//!
//! `/voicebuttons` lists the call with Open DM, mute and deafen buttons on each person, and
//! the same actions sit on a person's right-click menu while you share a call with them.
//! The buttons on the voice panel's own rows need a fork hook (see the README).

mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use exports::sunbird::plugin::{
   commands_handler::Outcome,
   ui_handler::Event,
};
use logic::{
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
   host::current_user,
   json::Value,
   log::{
      Level,
      write,
   },
   types::Place,
   ui::{
      Action,
      Align,
      Button,
      ButtonStyle,
      Choice,
      Component,
      Dialog,
      DialogSize,
      MenuAction,
      MenuTarget,
      Mounted,
      Node,
      Scroll,
      Space,
      Stack,
      Text,
      TextStyle,
      UiError,
      add_menu_action,
      choose,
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
      description = "Show Open DM on each person in /voicebuttons and their menu",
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
      description = "The mute and deafen buttons change the server mute instead when you are in a server call, if Discord lets you. Everyone notices",
      default = false
   )]
   use_server:             bool,
   #[setting(
      key = "serverSelf",
      title = "Also server mute or deafen yourself",
      description = "With server mute and deafen on, muting someone also does the same to you on the server",
      default = false
   )]
   server_self:            bool,
   #[setting(
      key = "showButtonsSelf",
      title = "Buttons on your own row",
      description = "Whether your own row in /voicebuttons has working buttons, no buttons, or greyed-out buttons",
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
      description = "In /voicebuttons, whether each row's buttons come before the name (left) or after it (right)",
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

struct Row {
   user:      u64,
   is_me:     bool,
   name:      Node,
   mute:      Option<Node>,
   deafen:    Option<Node>,
   muted:     bool,
   video_off: bool,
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
   in_call:     HashMap<u64, u64>,
   my_channel:  Option<u64>,
   my_guild:    Option<u64>,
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
   options:   &'a Options,
   is_me:     bool,
   muted:     bool,
   video_off: bool,
   server:    bool,
   disabled:  bool,
}

fn row_for(person: &Person, n: usize, spec: &RowSpec<'_>) -> Result<(Node, Row), UiError> {
   let RowSpec { options, is_me, muted, video_off, server, disabled } = *spec;
   let row = Node::create(ROOT, &Component::Row(stack(Space::Md, Align::Center)))?;
   let name = Node::create(logic::NAME_BASE + n as u32, &text(logic::line(person), TextStyle::Body))?;
   let deafened = logic::deafened_for_me(muted, video_off, options.disable_video);
   // (tag, label, which handle to keep: 0 none, 1 mute, 2 deafen)
   let mut buttons: Vec<(u32, String, u8)> = Vec::new();
   if options.show_chat && !is_me {
      buttons.push((logic::DM_BASE + n as u32, "Open DM".to_owned(), 0));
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
   Ok((row, Row { user: person.user, is_me, name, mute, deafen, muted, video_off }))
}

/// Opens the box for `people`, with how many more there were.
async fn open(people: Vec<Person>, hidden: usize, guild: Option<u64>) -> Result<(), UiError> {
   let options = Options::load();
   let me = current_user();
   let my_state = voice::state().await.ok();
   let mut states: Vec<(bool, bool)> = Vec::with_capacity(people.len());
   for person in &people {
      if Some(person.user) == me {
         states.push(match &my_state {
            Some(state) => (state.self_mute, !state.self_video),
            None => (person.muted, !person.video),
         });
      } else {
         let muted = voice::local_mute(person.user).await.unwrap_or(false);
         let video_off = voice::local_video_off(person.user).await.unwrap_or(false);
         states.push((muted, video_off));
      }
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
         muted: states[n].0,
         video_off: states[n].1,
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

fn refresh_row_labels(n: usize) {
   let options = Options::load();
   STATE.with_borrow(|state| {
      if let Some(row) = state.rows.get(n) {
         let deafened = logic::deafened_for_me(row.muted, row.video_off, options.disable_video);
         if let Some(mute) = &row.mute {
            let _ = mute.update(&button(
               &mute_button_label(row.is_me, row.muted),
               ButtonStyle::Secondary,
               false,
            ));
         }
         if let Some(deafen) = &row.deafen {
            let _ = deafen.update(&button(
               &deafen_button_label(row.is_me, deafened),
               ButtonStyle::Secondary,
               false,
            ));
         }
      }
   });
}

/// Flips whether row `n`'s person is muted, their server mute with the server setting on.
async fn toggle_mute(n: usize) {
   let options = Options::load();
   let Some((user, is_me)) = STATE.with_borrow(|state| {
      state.rows.get(n).map(|row| (row.user, row.is_me))
   }) else {
      return;
   };
   let guild = STATE.with_borrow(|state| state.guild);
   if is_me {
      if options.use_server && options.server_self
         && let Some(guild) = guild
      {
         if let Err(err) = server_change_for(user, guild).await {
            toast(&format!("Voice Buttons: {err}."));
         }
         return;
      }
      let Ok(voice_state) = voice::state().await else { return };
      let now = !voice_state.self_mute;
      if let Err(err) = voice::set_self_mute(now).await {
         toast(&format!("Voice Buttons: {}.", why(&err)));
         return;
      }
      STATE.with_borrow_mut(|state| {
         if let Some(row) = state.rows.get_mut(n).filter(|row| row.is_me) {
            row.muted = now;
         }
      });
      refresh_row_labels(n);
      return;
   }
   if options.use_server
      && let Some(guild) = guild
   {
      if let Err(err) = server_change_for(user, guild).await {
         toast(&format!("Voice Buttons: {err}."));
      }
      return;
   }
   let now = match voice::local_mute(user).await {
      Ok(now) => !now,
      Err(err) => {
         toast(&format!("Voice Buttons: {}.", why(&err)));
         return;
      },
   };
   if let Err(err) = voice::set_local_mute(user, now).await {
      toast(&format!("Voice Buttons: {}.", why(&err)));
      return;
   }
   STATE.with_borrow_mut(|state| {
      if let Some(row) = state.rows.get_mut(n).filter(|row| row.user == user) {
         row.muted = now;
      }
   });
   refresh_row_labels(n);
}

/// Flips whether row `n`'s person is deafened for you: muted, and their camera hidden too
/// when that setting is on. Their soundboard cannot be muted from a plugin yet.
async fn toggle_deafen(n: usize) {
   let options = Options::load();
   let Some((user, is_me, muted, video_off)) = STATE.with_borrow(|state| {
      state.rows.get(n).map(|row| (row.user, row.is_me, row.muted, row.video_off))
   }) else {
      return;
   };
   let guild = STATE.with_borrow(|state| state.guild);
   if is_me {
      if options.use_server && options.server_self
         && let Some(guild) = guild
      {
         if let Err(err) = server_change_for(user, guild).await {
            toast(&format!("Voice Buttons: {err}."));
         }
         return;
      }
      let Ok(voice_state) = voice::state().await else { return };
      let now = !voice_state.self_deaf;
      if let Err(err) = voice::set_self_deaf(now).await {
         toast(&format!("Voice Buttons: {}.", why(&err)));
         return;
      }
      STATE.with_borrow_mut(|state| {
         if let Some(row) = state.rows.get_mut(n).filter(|row| row.is_me) {
            row.muted = now;
            row.video_off = now;
         }
      });
      refresh_row_labels(n);
      return;
   }
   if options.use_server
      && let Some(guild) = guild
   {
      if let Err(err) = server_change_for(user, guild).await {
         toast(&format!("Voice Buttons: {err}."));
      }
      return;
   }
   let was = logic::deafened_for_me(muted, video_off, options.disable_video);
   let now = !was;
   if let Err(err) = voice::set_local_mute(user, now).await {
      toast(&format!("Voice Buttons: {}.", why(&err)));
      return;
   }
   if options.disable_video
      && let Err(err) = voice::set_local_video_off(user, now).await
   {
      log(&format!("could not change their camera: {}", why(&err)));
   }
   STATE.with_borrow_mut(|state| {
      if let Some(row) = state.rows.get_mut(n).filter(|row| row.user == user) {
         row.muted = now;
         if options.disable_video {
            row.video_off = now;
         }
      }
   });
   refresh_row_labels(n);
}

/// Applies one server mute or deafen change to `user` in `guild`.
async fn apply_server(guild: u64, user: u64, change: ServerChange) -> Result<(), String> {
   let reply = send(Write {
      method: WriteMethod::Patch,
      path:   format!("/guilds/{guild}/members/{user}"),
      body:   Some(change.body()),
   })
   .await
   .map_err(|err| err.name().to_owned())?;
   if reply.status >= 300 {
      return Err(logic::refusal(reply.status));
   }
   Ok(())
}

/// Asks whether to server mute or deafen `user`, then does it. What to offer comes from
/// Discord, since the voice engine's "muted" mixes a server mute with the person's own.
async fn server_change_for(user: u64, guild: u64) -> Result<(), String> {
   let options = Options::load();
   let reply = get(format!("/guilds/{guild}/voice-states/{user}")).await.map_err(|err| err.name().to_owned())?;
   if reply.status != 200 {
      return Err(logic::refusal(reply.status));
   }
   let seat = Value::parse(&reply.body).ok_or("Discord's answer was not readable")?;
   let flag = |key: &str| seat.get(key).and_then(|on| on.boolean());
   let (Some(muted), Some(deafened)) = (flag("mute"), flag("deaf")) else {
      return Err("Discord did not say if they are muted".to_owned());
   };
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
   apply_server(guild, user, change).await?;
   toast(&format!("Done: {}", change.label()));
   // The serverSelf setting does the same to you, so let a failure there be heard.
   if options.server_self
      && let Some(me) = current_user()
      && Some(user) != Some(me)
      && let Err(err) = apply_server(guild, me, change).await
   {
      toast(&format!("Voice Buttons: could not do the same to you ({err})."));
   }
   Ok(())
}

fn snowflake(value: Option<Value>) -> Option<u64> {
   value.and_then(|value| value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned()))
}

/// Keeps `in_call` and my own seat from one voice state entry.
fn apply_voice_entry(entry: &Value) {
   let Some(user) = snowflake(entry.get("user_id")) else { return };
   let channel = snowflake(entry.get("channel_id"));
   let me = current_user();
   STATE.with_borrow_mut(|state| {
      match channel {
         Some(channel) => {
            state.in_call.insert(user, channel);
         },
         None => {
            state.in_call.remove(&user);
         },
      }
      if Some(user) == me {
         state.my_channel = channel;
         state.my_guild = snowflake(entry.get("guild_id"));
      }
   });
}

/// Fills the seat cache from the voice engine, for seats that were already taken
/// before this plugin was turned on.
async fn seed_seats() {
   let Ok(state) = voice::state().await else { return };
   STATE.with_borrow_mut(|seat| {
      seat.my_channel = state.channel;
      seat.my_guild = state.guild;
   });
   if let Ok(people) = voice::participants(None).await
      && let Some(channel) = state.channel
   {
      STATE.with_borrow_mut(|state| {
         for person in people {
            state.in_call.insert(person.user, channel);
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

struct VoiceButtons;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [voice, gateway, discord_read, discord_write],
   enabled: false,
   warning: "/voicebuttons and the menu rows act only when you press them. Server mute and deafen apply to everyone, if you may do that there.",
   description: "Voice Buttons: /voicebuttons lists your call with DM, mute and deafen buttons on each person, also on their menu",
   version: "0.2.0",
   author: "Halo (from Equicord's VoiceButtons)",
)]
impl Plugin for VoiceButtons {
   async fn init() -> Result<(), String> {
      let none = || Filter { channel: None, guild: None, author: None };
      let first = subscribe(GATEWAY, sunbird_sdk::Event::VoiceStateUpdate.name(), none())
         .map_err(|err| format!("VOICE_STATE_UPDATE: {}", err.name()))?;
      let second = subscribe(GATEWAY, sunbird_sdk::Event::VoiceStateUpdateBatch.name(), none())
         .map_err(|err| format!("VOICE_STATE_UPDATE_BATCH: {}", err.name()))?;
      STATE.with_borrow_mut(|state| state.hooks = vec![first, second]);
      sync_menu();
      seed_seats().await;
      let command = register(0, "voicebuttons", "List the people in your call, with a DM, mute and deafen button on each", None)
         .map_err(|err| format!("/voicebuttons: {err:?}"))?;
      STATE.with_borrow_mut(|state| state.command = Some(command));
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _settings: Options) {
      sync_menu();
   }

   async fn account_switched(_user: u64) {
      STATE.with_borrow_mut(|state| {
         state.in_call.clear();
         state.my_channel = None;
         state.my_guild = None;
         state.known.clear();
      });
      seed_seats().await;
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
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
         let Some(channel) = state.in_call.get(&user) else { return false };
         if state.my_channel != Some(*channel) {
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
         MENU_DM => {
            if let Err(err) = open_dm(user).await {
               toast(&format!("Voice Buttons: could not open the DM ({err})."));
            }
         },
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
               if let Some(user) = STATE.with_borrow(|state| state.rows.get(n).map(|row| row.user))
                  && let Err(err) = open_dm(user).await
               {
                  toast(&format!("Voice Buttons: could not open the DM ({err})."));
               }
            },
            Some(Press::Mute(n)) => toggle_mute(n).await,
            Some(Press::Deafen(n)) => toggle_deafen(n).await,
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
