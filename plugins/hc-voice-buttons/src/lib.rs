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
   host::current_user,
   json::Value,
   log::{
      Level,
      write,
   },
   types::Place,
   ui::{
      Align,
      Button,
      ButtonStyle,
      Choice,
      Component,
      Dialog,
      DialogSize,
      Mounted,
      Node,
      Scroll,
      Space,
      Stack,
      Text,
      TextStyle,
      UiError,
      choose,
      navigate,
      open_dialog,
      toast,
   },
   voice,
};

const ROOT: u32 = 1;
const CLOSE: u32 = 2;
const REFRESH: u32 = 3;

struct Row {
   user:  u64,
   name:  Node,
   mute:  Node,
   muted: bool,
}

#[derive(Default)]
struct State {
   command: Option<Command>,
   dialog:  Option<Mounted>,
   rows:    Vec<Row>,
   /// The server the listed call is in, none in a DM or group call.
   guild:   Option<u64>,
   /// Display names already looked up, by user id.
   known:   HashMap<u64, String>,
   /// Counts the boxes opened, so a name lookup for an old box drops its answer.
   opened:  u32,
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

fn button(label: &str, style: ButtonStyle) -> Component {
   Component::Button(Button {
      label: label.to_owned(),
      icon: None,
      style,
      active: false,
      disabled: false,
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

async fn lookup(user: u64) -> Option<String> {
   if let Some(name) = STATE.with_borrow(|state| state.known.get(&user).cloned()) {
      return Some(name);
   }
   let reply = get(format!("/users/{user}")).await.ok().filter(|reply| reply.status == 200)?;
   let json = Value::parse(&reply.body)?;
   let name = json
      .get("global_name")
      .and_then(|name| name.text())
      .filter(|name| !name.is_empty())
      .or_else(|| json.get("username")?.text())?;
   STATE.with_borrow_mut(|state| state.known.insert(user, name.clone()));
   Some(name)
}

fn row_for(person: &Person, n: usize, muted: bool, server: bool) -> Result<(Node, Row), UiError> {
   let row = Node::create(ROOT, &Component::Row(stack(Space::Md, Align::Center)))?;
   let name = Node::create(logic::NAME_BASE + n as u32, &text(logic::line(person), TextStyle::Body))?;
   row.insert(&name, None);
   row.insert(&Node::create(logic::DM_BASE + n as u32, &button("Open DM", ButtonStyle::Secondary))?, None);
   let mute = Node::create(logic::MUTE_BASE + n as u32, &button(logic::mute_label(muted), ButtonStyle::Secondary))?;
   row.insert(&mute, None);
   if server {
      row.insert(&Node::create(logic::SERVER_BASE + n as u32, &button("Server", ButtonStyle::Secondary))?, None);
   }
   Ok((row, Row { user: person.user, name, mute, muted }))
}

/// Opens the box for `people`, with how many more there were.
async fn open(people: Vec<Person>, hidden: usize, guild: Option<u64>) -> Result<(), UiError> {
   let mut muted = Vec::with_capacity(people.len());
   for person in &people {
      muted.push(voice::local_mute(person.user).await.unwrap_or(false));
   }
   let root = Node::create(ROOT, &Component::Column(stack(Space::Md, Align::Stretch)))?;
   let list = Node::create(ROOT, &Component::Scroll(Scroll { max_height: Some(480), columns: 1 }))?;
   let mut rows = Vec::with_capacity(people.len());
   let mut shown = Vec::new();
   for (n, person) in people.iter().enumerate() {
      let (row, kept) = row_for(person, n, muted[n], guild.is_some())?;
      list.insert(&row, None);
      rows.push(kept);
      shown.push(person.clone());
   }
   if people.is_empty() {
      list.insert(&Node::create(ROOT, &text("Nobody else is in your call.".to_owned(), TextStyle::Muted))?, None);
   }
   root.insert(&list, None);
   let footer = Node::create(ROOT, &Component::Row(stack(Space::Sm, Align::End)))?;
   footer.insert(&Node::create(REFRESH, &button("Refresh", ButtonStyle::Secondary))?, None);
   footer.insert(&Node::create(CLOSE, &button("Close", ButtonStyle::Primary))?, None);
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
   for (n, person) in people.iter().enumerate() {
      if STATE.with_borrow(|state| state.opened != opened) {
         return;
      }
      let Some(name) = lookup(person.user).await else { continue };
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
   let people = match voice::participants(None).await {
      Ok(people) => people,
      Err(err) => return Some(format!("Voice Buttons: {}.", why(&err))),
   };
   let guild = voice::state().await.ok().and_then(|state| state.guild);
   let known = STATE.with_borrow(|state| state.known.clone());
   let people = people
      .into_iter()
      .map(|person| Person {
         user:      person.user,
         name:      known.get(&person.user).cloned().unwrap_or_else(|| logic::placeholder(person.user)),
         speaking:  person.speaking,
         muted:     person.muted,
         deafened:  person.deafened,
         video:     person.video,
         streaming: person.streaming,
      })
      .collect();
   let (people, hidden) = logic::rows(people, current_user());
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

/// Flips whether row `n`'s person is muted for you, on this device only.
async fn toggle_mute(n: usize) {
   let Some((user, was)) = STATE.with_borrow(|state| state.rows.get(n).map(|row| (row.user, row.muted))) else {
      return;
   };
   // Read it again, since it may have changed since the box was drawn.
   let now = match voice::local_mute(user).await {
      Ok(now) => now,
      Err(err) => {
         toast(&format!("Voice Buttons: {}.", why(&err)));
         return;
      },
   };
   if now != was {
      log("a mute changed outside the box");
   }
   if let Err(err) = voice::set_local_mute(user, !now).await {
      toast(&format!("Voice Buttons: {}.", why(&err)));
      return;
   }
   STATE.with_borrow_mut(|state| {
      if let Some(row) = state.rows.get_mut(n).filter(|row| row.user == user) {
         row.muted = !now;
         let _ = row.mute.update(&button(logic::mute_label(!now), ButtonStyle::Secondary));
      }
   });
}

/// Asks whether to server mute or deafen row `n`'s person, then does it. What to offer comes from
/// Discord, since the voice engine's "muted" mixes a server mute with the person's own.
async fn server_change(n: usize) -> Result<(), String> {
   let Some((user, guild)) = STATE.with_borrow(|state| Some((state.rows.get(n)?.user, state.guild?))) else {
      return Ok(());
   };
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
   let name = lookup(user).await.unwrap_or_else(|| logic::placeholder(user));
   let picked = choose(Some(name), Some("Everyone in the call notices this.".to_owned()), choices).await;
   let Some(change) = picked.and_then(|index| offered.get(index as usize)) else {
      return Ok(());
   };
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
   toast(&format!("Done: {}", change.label()));
   Ok(())
}

struct VoiceButtons;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [voice, discord_read, discord_write],
   enabled: false,
   warning: "/voicebuttons opens a DM or mutes someone only when you press its button. The Server button mutes or deafens them for everyone, if you may do that there.",
   description: "Voice Buttons: /voicebuttons lists your call with a DM button and a mute button on each person",
   version: "0.1.0",
   author: "Halo (from Equicord's VoiceButtons)",
)]
impl Plugin for VoiceButtons {
   async fn init() -> Result<(), String> {
      let command = register(0, "voicebuttons", "List the people in your call, with a DM and a mute button on each", None)
         .map_err(|err| format!("/voicebuttons: {err:?}"))?;
      STATE.with_borrow_mut(|state| state.command = Some(command));
      Ok(())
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
            Some(Press::Server(n)) => {
               if let Err(err) = server_change(n).await {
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
