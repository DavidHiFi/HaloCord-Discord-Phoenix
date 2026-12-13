mod logic;

use std::{
   cell::{
      Cell,
      RefCell,
   },
   collections::HashMap,
};

use logic::{
   Fake,
   Sample,
   Tracker,
};
use sunbird::plugin::{
   commands::{
      Command,
      Outcome,
      register,
   },
   discord::get,
   host::{
      current_user,
      defer,
      now,
      sleep,
   },
   json::Value,
   types::Place,
   ui::{
      Decorator,
      Piece,
      Rendered,
      decorate,
      toast,
   },
   voice,
};
use sunbird_sdk::Decoration;

const LOOP: u32 = 1;
const NAMES: u32 = 2;
const COMMAND: u32 = 3;
/// How often the channel is checked while in voice. Discord's speaking flag flips every 50 ms, so
/// four looks a second still sees each pause between words of real talk.
const IN_VOICE_MS: u32 = 250;
/// How often the plugin looks whether the account joined voice.
const IDLE_MS: u32 = 2000;
const RED: u32 = 0xFFED_4245;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "memberList",
      title = "Mark in the member list",
      description = "Shows a red label after the name of anyone caught faking, in the member list",
      default = true
   )]
   member_list: bool,
   #[setting(
      key = "notify",
      title = "Pop-up when someone is caught",
      description = "Shows a short pop-up the moment someone is caught talking while shown as muted or deafened",
      default = true
   )]
   notify:      bool,
   #[setting(
      key = "speakingChecks",
      title = "How sure before marking",
      description = "How many times someone must be heard talking while shown as muted (four checks a second). Higher means fewer mistakes. 3 to 40",
      default = 8.0
   )]
   checks:      f64,
   #[setting(
      key = "muteLabel",
      title = "Label for a fake mute",
      description = "The text shown after the name of someone talking while shown as muted",
      default = "Fake mute"
   )]
   mute_label:  String,
   #[setting(
      key = "deafLabel",
      title = "Label for a fake deafen",
      description = "The text shown after the name of someone talking while shown as deafened",
      default = "Fake deafen"
   )]
   deaf_label:  String,
}

#[derive(Default)]
struct State {
   tracker: Tracker,
   names:   Option<Decorator>,
   command: Option<Command>,
   /// Display names already looked up, by user id.
   known:   HashMap<u64, String>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   static RUN: Cell<u64> = const { Cell::new(0) };
}

fn redraw(users: &[u64]) {
   STATE.with_borrow(|state| {
      if let Some(names) = &state.names {
         for user in users {
            names.invalidate(Some(*user));
         }
      }
   });
}

async fn name_of(user: u64) -> String {
   if let Some(name) = STATE.with_borrow(|state| state.known.get(&user).cloned()) {
      return name;
   }
   let found = match get(format!("/users/{user}")).await {
      Ok(reply) if reply.status == 200 => Value::parse(&reply.body).and_then(|json| {
         json.get("global_name")
            .and_then(|name| name.text())
            .or_else(|| json.get("username")?.text())
      }),
      _ => None,
   };
   let name = found.unwrap_or_else(|| format!("User {user}"));
   STATE.with_borrow_mut(|state| state.known.insert(user, name.clone()));
   name
}

/// One look at the channel. Gives back whether the account is in voice.
async fn look() -> bool {
   let people = match voice::participants(None).await {
      Ok(people) => people,
      Err(_) => {
         let cleared = STATE.with_borrow_mut(|state| state.tracker.clear());
         redraw(&cleared);
         return false;
      },
   };
   let seen: Vec<Sample> = people
      .iter()
      .map(|person| {
         Sample {
            user:     person.user,
            speaking: person.speaking,
            muted:    person.muted,
            deafened: person.deafened,
         }
      })
      .collect();
   let needed = logic::samples(Options::load().checks);
   let changes =
      STATE.with_borrow_mut(|state| state.tracker.step(&seen, current_user(), now(), needed));
   redraw(&changes.cleared);
   for (user, fake) in changes.marked {
      // Someone muted on this device may still show a speaking flag; leave them alone.
      if voice::local_mute(user).await != Ok(false) {
         STATE.with_borrow_mut(|state| state.tracker.excuse(user));
         continue;
      }
      redraw(&[user]);
      if Options::load().notify {
         let name = name_of(user).await;
         toast(&logic::notice(&name, fake));
      }
   }
   true
}

fn restart() {
   let run = RUN.get() + 1;
   RUN.set(run);
   defer(LOOP, run);
}

struct VoiceFakeDetector;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [voice, discord_read],
   description: "Marks people in your voice channel who show as muted or deafened but are still talking",
   version: "0.1.0",
   author: "HaloCord (from TestCord's VoiceFakeDetector)",
   enabled: false,
)]
impl Plugin for VoiceFakeDetector {
   async fn init() -> Result<(), String> {
      let names = decorate(NAMES, Decoration::MemberName.name(), 0)
         .map_err(|err| format!("member-name: {}", err.name()))?;
      let command = register(COMMAND, "fakevoice", "List who in your voice channel is faking their mute", None)
         .map_err(|err| format!("/fakevoice: {}", err.name()))?;
      STATE.with_borrow_mut(|state| {
         state.names = Some(names);
         state.command = Some(command);
      });
      restart();
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      STATE.with_borrow(|state| {
         if let Some(names) = &state.names {
            names.invalidate(None);
         }
      });
   }

   async fn deferred(_tag: u32, run: u64) {
      while RUN.get() == run {
         let in_voice = look().await;
         sleep(if in_voice { IN_VOICE_MS } else { IDLE_MS }).await;
      }
   }

   async fn command(_tag: u32, _args: String, _place: Place) -> Outcome {
      let marked = STATE.with_borrow(|state| state.tracker.marked());
      let mut named = Vec::with_capacity(marked.len());
      for (user, fake) in marked {
         named.push((name_of(user).await, fake));
      }
      Outcome::Reply(logic::listing(&named))
   }

   fn render(tag: u32, id: u64) -> Option<Rendered> {
      if tag != NAMES {
         return None;
      }
      let options = Options::load();
      if !options.member_list {
         return None;
      }
      let fake = STATE.with_borrow(|state| state.tracker.mark(id))?;
      let label = match fake {
         Fake::Muted => options.mute_label,
         Fake::Deafened => options.deaf_label,
      };
      let label = label.trim();
      (!label.is_empty()).then(|| {
         Rendered {
            pieces: vec![Piece {
               text:  format!(" {label}"),
               color: Some(RED),
               icons: Vec::new(),
            }],
            tint:   None,
         }
      })
   }
}
