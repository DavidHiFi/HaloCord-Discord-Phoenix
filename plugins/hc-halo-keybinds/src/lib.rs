mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
   log::{
      Level,
      write,
   },
   storage,
   types::Place,
   ui::{
      Mounted,
      Shortcut,
      UiError,
      add_global_shortcut,
      toast,
   },
   voice::{
      self,
      VoiceError,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "muteKeys",
      title = "Mute keys",
      description = "Mutes or unmutes you, like ctrl+alt+m. Needs Ctrl or Alt, F13 to F24 work alone. Empty turns it off",
      default = "ctrl+alt+m"
   )]
   mute:   String,
   #[setting(
      key = "deafenKeys",
      title = "Deafen keys",
      description = "Deafens or undeafens you, like ctrl+alt+d. Empty turns it off",
      default = "ctrl+alt+d"
   )]
   deafen: String,
   #[setting(
      key = "leaveKeys",
      title = "Leave call keys",
      description = "Leaves the voice channel or call you are in. Empty turns it off",
      default = ""
   )]
   leave:  String,
   #[setting(
      key = "rejoinKeys",
      title = "Rejoin keys",
      description = "Joins the last voice channel or call you left with the leave keys. Empty turns it off",
      default = ""
   )]
   rejoin: String,
   #[setting(
      key = "cameraKeys",
      title = "Camera off keys",
      description = "Turns your camera off. Empty turns it off",
      default = ""
   )]
   camera: String,
   #[setting(
      key = "notes",
      title = "Say what a key did",
      description = "Shows a short note in Discord each time a key works",
      default = false
   )]
   notes:  bool,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Mute,
   Deafen,
   Leave,
   Rejoin,
   Camera,
}

const LAST_CALL: &str = "lastCall";

thread_local! {
   static HELD: RefCell<Vec<Mounted>> = const { RefCell::new(Vec::new()) };
}

fn sync_keys(options: &Options) {
   let wanted = [
      (Hook::Mute, "Mute", &options.mute),
      (Hook::Deafen, "Deafen", &options.deafen),
      (Hook::Leave, "Leave call", &options.leave),
      (Hook::Rejoin, "Rejoin", &options.rejoin),
      (Hook::Camera, "Camera off", &options.camera),
   ];
   let mut held = Vec::new();
   let mut problems = Vec::new();
   // The old keys go first, or a key kept across a settings change would be refused as taken.
   HELD.with_borrow_mut(Vec::clear);
   for (tag, what, text) in wanted {
      let keys = match logic::parse(text) {
         Ok(Some(keys)) => keys,
         Ok(None) => continue,
         Err(refusal) => {
            problems.push(format!("{what}: {} {}", text.trim(), refusal.text()));
            continue;
         },
      };
      let shortcut = Shortcut {
         key:   keys.key.clone(),
         ctrl:  keys.ctrl,
         shift: keys.shift,
         alt:   keys.alt,
      };
      match add_global_shortcut(tag.into(), &shortcut) {
         Ok(mounted) => held.push(mounted),
         Err(err) => {
            let label = logic::label(&keys);
            write(Level::Info, &format!("no global key {label}: {}", err.name()));
            problems.push(match err {
               UiError::Failed => format!("{what}: {label} is taken by another program"),
               UiError::NotFoundInThisBuild | UiError::Invalid => {
                  format!("{what}: {label} is not a key Sunbird can use")
               },
               UiError::NotOnThisPlatform | UiError::Refused | UiError::WrongKind => {
                  format!("{what}: global keys don't work on this Discord")
               },
            });
         },
      }
   }
   HELD.with_borrow_mut(|keys| *keys = held);
   if !problems.is_empty() {
      toast(&format!("Halo Keybinds: {}", problems.join(". ")));
   }
}

fn trouble(err: VoiceError) -> &'static str {
   match err {
      VoiceError::NotConnected => "You are not in a call",
      VoiceError::NotOnThisPlatform => "This Discord can't do that",
      VoiceError::BadArgument | VoiceError::Failed => "Discord refused",
   }
}

/// Runs one key's job and gives back what happened, for the note.
async fn run(hook: Hook) -> Result<&'static str, VoiceError> {
   match hook {
      Hook::Mute => {
         let state = voice::state().await?;
         if !state.connected {
            return Err(VoiceError::NotConnected);
         }
         voice::set_self_mute(!state.self_mute).await?;
         Ok(if state.self_mute { "Unmuted" } else { "Muted" })
      },
      Hook::Deafen => {
         let state = voice::state().await?;
         if !state.connected {
            return Err(VoiceError::NotConnected);
         }
         voice::set_self_deaf(!state.self_deaf).await?;
         Ok(if state.self_deaf { "Undeafened" } else { "Deafened" })
      },
      Hook::Leave => {
         let state = voice::state().await?;
         let Some(channel) = state.channel.filter(|_| state.connected) else {
            return Err(VoiceError::NotConnected);
         };
         if let Err(err) = storage::set(LAST_CALL, &logic::save_call(state.guild, channel)) {
            write(Level::Warn, &format!("last call not saved: {}", err.name()));
         }
         voice::leave().await?;
         Ok("Left the call")
      },
      Hook::Rejoin => {
         let Some((guild, channel)) = storage::get(LAST_CALL).and_then(|text| logic::load_call(&text))
         else {
            return Ok("No call to rejoin yet");
         };
         voice::join(guild, channel).await?;
         Ok("Rejoined the call")
      },
      Hook::Camera => {
         voice::camera_off().await?;
         Ok("Camera off")
      },
   }
}

struct HaloKeybinds;

#[sunbird_sdk::plugin(
   name: "Halo Keybinds",
   platform: "windows-x86_64",
   tags: Hook,
   settings: Options,
   grants: [voice],
   description: "Mute, deafen and leave keys that work while another program is in front",
   version: "0.1.0",
   author: "Biszare (from HaloCord's HaloKeybinds)",
)]
impl Plugin for HaloKeybinds {
   async fn init() -> Result<(), String> {
      sync_keys(&Options::load());
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if !matches!(key, OptionsKey::Notes) {
         sync_keys(&options);
      }
   }

   async fn ui_event(tag: Hook, event: Event, _place: Place) {
      if !matches!(event, Event::Press) {
         return;
      }
      let done = run(tag).await;
      match done {
         Ok(note) if Options::load().notes => toast(note),
         Ok(_) => {},
         Err(err) => {
            write(Level::Info, &format!("key did nothing: {}", err.name()));
            if Options::load().notes {
               toast(trouble(err));
            }
         },
      }
   }
}
