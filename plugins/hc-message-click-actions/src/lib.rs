mod logic;

use std::{
   cell::RefCell,
   collections::VecDeque,
};

use logic::Act;
use sunbird::plugin::{
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   entities::Message,
   host::{
      current_user,
      defer,
   },
   ui::{
      Gesture,
      Mounted,
      TapModifier,
      add_double_tap_with_modifier,
      copy,
      toast,
   },
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Action {
   #[choice(value = "none", label = "Nothing")]
   Nothing,
   #[choice(value = "reply", label = "Reply")]
   Reply,
   #[choice(value = "edit", label = "Edit (your messages only)")]
   Edit,
   #[choice(value = "copyContent", label = "Copy the text")]
   CopyContent,
   #[choice(value = "copyLink", label = "Copy the link")]
   CopyLink,
   #[choice(value = "copyId", label = "Copy the message ID")]
   CopyId,
   #[choice(value = "copyUserId", label = "Copy the author's ID")]
   CopyUserId,
   #[choice(value = "react", label = "React with your emoji")]
   React,
   #[choice(value = "pin", label = "Pin")]
   Pin,
   #[choice(value = "delete", label = "Delete")]
   Delete,
}

impl Action {
   const fn act(self) -> Act {
      match self {
         Self::Nothing => Act::Nothing,
         Self::Reply => Act::Reply,
         Self::Edit => Act::Edit,
         Self::CopyContent => Act::CopyContent,
         Self::CopyLink => Act::CopyLink,
         Self::CopyId => Act::CopyId,
         Self::CopyUserId => Act::CopyUserId,
         Self::React => Act::React,
         Self::Pin => Act::Pin,
         Self::Delete => Act::Delete,
      }
   }
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Key {
   #[choice(value = "none", label = "No key")]
   Nothing,
   #[choice(value = "ctrl", label = "Ctrl")]
   Ctrl,
   #[choice(value = "shift", label = "Shift")]
   Shift,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "doubleClickAction",
      title = "Double click on your messages",
      description = "What a double click on one of your own messages does",
      default = Action::Edit
   )]
   own:     Action,
   #[setting(
      key = "doubleClickOthersAction",
      title = "Double click on other people's messages",
      description = "What a double click on someone else's message does",
      default = Action::Reply
   )]
   others:  Action,
   #[setting(
      key = "doubleClickModifier",
      title = "Key to hold",
      description = "Only act on a double click while this key is held",
      default = Key::Nothing
   )]
   key:     Key,
   #[setting(
      key = "reactEmoji",
      title = "Reaction emoji",
      description = "The emoji the react action adds: an emoji, or a server emoji as <:name:id>",
      default = "💀"
   )]
   emoji:   String,
   #[setting(
      key = "disableInDms",
      title = "Off in DMs",
      description = "Do nothing on clicks in direct messages and group DMs",
      default = false
   )]
   no_dms:  bool,
   #[setting(
      key = "confirmToast",
      title = "Say what happened",
      description = "Show a short note after a copy, reaction, pin or delete",
      default = true
   )]
   notes:   bool,
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Double,
   Run,
}

struct Pending {
   act:     Act,
   channel: u64,
   id:      u64,
}

#[derive(Default)]
struct State {
   tap:     Option<Mounted>,
   pending: VecDeque<Pending>,
   run:     u64,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn place(options: &Options) {
   let key = match options.key {
      Key::Nothing => None,
      Key::Ctrl => Some(TapModifier::Ctrl),
      Key::Shift => Some(TapModifier::Shift),
   };
   STATE.with_borrow_mut(|state| state.tap = None);
   let tap = add_double_tap_with_modifier(Hook::Double.into(), key).ok();
   STATE.with_borrow_mut(|state| state.tap = tap);
}

fn note(options: &Options, text: &str) {
   if options.notes {
      toast(text);
   }
}

/// The action a click on `message` asks for under `options`.
fn chosen(options: &Options, message: &Message) -> Act {
   if options.no_dms && message.guild().is_none() {
      return Act::Nothing;
   }
   let me = current_user();
   let author = message.author().and_then(|user| user.id());
   if me.is_some() && author == me { options.own.act() } else { options.others.act().for_others() }
}

/// Runs `act` on `message` now when it needs no request, or queues it for `deferred`.
fn perform(options: &Options, act: Act, message: &Message) -> Option<Gesture> {
   let (Some(channel), Some(id)) = (message.channel(), message.id()) else {
      return None;
   };
   match act {
      Act::Nothing => None,
      Act::Reply => Some(Gesture::Reply),
      Act::Edit => Some(Gesture::Edit),
      Act::CopyContent => {
         copy(&message.content().unwrap_or_default());
         note(options, "Copied the message text.");
         None
      },
      Act::CopyLink => {
         copy(&logic::link(message.guild(), channel, id));
         note(options, "Copied the message link.");
         None
      },
      Act::CopyId => {
         copy(&id.to_string());
         note(options, "Copied the message ID.");
         None
      },
      Act::CopyUserId => {
         if let Some(user) = message.author().and_then(|user| user.id()) {
            copy(&user.to_string());
            note(options, "Copied the author's ID.");
         }
         None
      },
      Act::Delete | Act::React | Act::Pin => {
         let run = STATE.with_borrow_mut(|state| {
            state.pending.push_back(Pending { act, channel, id });
            state.run += 1;
            state.run
         });
         defer(Hook::Run.into(), run);
         None
      },
   }
}

async fn send_one(options: &Options, pending: Pending) {
   let Some((method, path)) = logic::request(pending.act, pending.channel, pending.id, &options.emoji) else {
      note(options, "Set a reaction emoji first.");
      return;
   };
   let method = if method == "delete" { WriteMethod::Delete } else { WriteMethod::Put };
   let done = match pending.act {
      Act::Delete => "Deleted the message.",
      Act::Pin => "Pinned the message.",
      _ => "Reacted.",
   };
   match send(Write { method, path, body: None }).await {
      Ok(response) if (200..300).contains(&response.status) => note(options, done),
      Ok(response) => toast(&format!("Discord said no (HTTP {}).", response.status)),
      Err(err) => toast(&format!("Could not reach Discord ({}).", err.name())),
   }
}

struct MessageClickActions;

#[sunbird_sdk::plugin(
   platform: "desktop",
   tags: Hook,
   settings: Options,
   grants: [discord_write],
   description: "Double click a message to reply, edit, copy it, react, pin or delete it",
   version: "0.1.0",
   author: "HaloCord (from Equicord's MessageClickActions)",
)]
impl Plugin for MessageClickActions {
   async fn init() -> Result<(), String> {
      place(&Options::load());
      Ok(())
   }

   fn double_tapped(_tag: Hook, message: &Message) -> Option<Gesture> {
      let options = Options::load();
      let act = chosen(&options, message);
      perform(&options, act, message)
   }

   async fn deferred(_tag: Hook, _run: u64) {
      let options = Options::load();
      while let Some(pending) = STATE.with_borrow_mut(|state| state.pending.pop_front()) {
         send_one(&options, pending).await;
      }
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if let OptionsKey::Key = key {
         place(&options);
      }
   }
}
