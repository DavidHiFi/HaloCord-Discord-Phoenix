//! Stereo Mode: a button by your name that switches the mic to Phoenix's studio input profile
//! (no echo cancelling, noise suppression or auto gain) and back to the profile you had.

mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use logic::Step;
use sunbird::plugin::{
   discord_write::command,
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
      Button,
      ButtonStyle,
      Component,
      Mounted,
      Node,
      mount,
      toast,
   },
};
use sunbird_sdk::Slot;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "stereoMode",
      title = "Stereo mode",
      description = "On puts your mic on Discord's studio profile, with no echo cancelling, noise suppression or auto gain. Off puts your saved profile back",
      default = false
   )]
   stereo_mode: bool,
   #[setting(
      key = "savedInputProfile",
      title = "Saved voice profile",
      description = "The voice profile you had before stereo mode, put back when it goes off. Stereo mode fills this in",
      default = ""
   )]
   saved:       String,
   #[setting(key = "button", title = "Button by your name", description = "A stereo mode switch by your name at the bottom left", default = true)]
   button:      bool,
   #[setting(key = "announce", title = "Say when it switches", description = "Show a short note each time stereo mode goes on or off", default = true)]
   announce:    bool,
}

const BUTTON: u32 = 1;
/// The original's HeadphonesIcon.
const STEREO: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path fill="currentColor" d="M12 3a9 9 0 0 0-8.95 10h1.87a5 5 0 0 1 4.1 2.13l1.37 1.97a3.1 3.1 0 0 1-.17 3.78 2.85 2.85 0 0 1-3.55.74 11 11 0 1 1 10.66 0c-1.27.71-2.73.23-3.55-.74a3.1 3.1 0 0 1-.17-3.78l1.38-1.97a5 5 0 0 1 4.1-2.13h1.86A9 9 0 0 0 12 3Z"/></svg>"#;

struct Shown {
   node:     Node,
   _mounted: Mounted,
}

thread_local! {
   static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
   static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn look(on: bool) -> Component {
   Component::Button(Button {
      label:    logic::label(on).to_owned(),
      icon:     Some(Icon::Svg(STEREO.to_owned())),
      style:    if on { ButtonStyle::Icon } else { ButtonStyle::Danger },
      active:   on,
      disabled: false,
   })
}

/// Shows, updates or takes down the button to match the settings.
fn place_button(options: &Options) {
   if !options.button {
      SHOWN.set(None);
      return;
   }
   let updated = SHOWN.with_borrow(|shown| {
      shown.as_ref().map(|shown| {
         let _ = shown.node.update(&look(options.stereo_mode));
      })
   });
   if updated.is_some() {
      return;
   }
   let placed = Node::create(BUTTON, &look(options.stereo_mode)).and_then(|node| Ok((mount(Slot::AccountActions.name(), &node)?, node)));
   match placed {
      Ok((mounted, node)) => SHOWN.set(Some(Shown { node, _mounted: mounted })),
      Err(err) => write(Level::Info, &format!("hc-stereo-mode: no button by your name: {}", err.name())),
   }
}

async fn profiles() -> Result<logic::Profiles, String> {
   let json = command("voice_input_profile".to_owned(), "{}".to_owned()).await?;
   logic::profiles_of(&json).ok_or_else(|| format!("unexpected answer {json}"))
}

async fn set_profile(profile: &str) -> Result<(), String> {
   let args = logic::set_args(profile).ok_or_else(|| format!("bad profile name {profile}"))?;
   command("set_voice_input_profile".to_owned(), args).await.map(|_| ())
}

fn mark(on: bool) {
   settings::set("stereoMode", &settings::Value::Switch(on));
}

fn forget() {
   settings::set("savedInputProfile", &settings::Value::None);
}

fn failed(what: &str, err: &str) {
   write(Level::Warn, &format!("hc-stereo-mode: {what}: {err}"));
   toast(&format!("Stereo Mode: {what}. Your voice settings were not changed."));
}

/// Takes stereo mode to `want_on`, saving or putting back the voice profile, and leaves the
/// `stereoMode` setting saying what really happened.
async fn go(want_on: bool) {
   let options = Options::load();
   let current = match profiles().await {
      Ok(current) => current,
      Err(err) => {
         mark(!want_on);
         failed("could not read your voice settings", &err);
         return;
      },
   };
   let note = match logic::plan(want_on, &current, &options.saved) {
      Step::Studio { save } => {
         settings::set("savedInputProfile", &settings::Value::Text(save.clone()));
         match set_profile(logic::STUDIO).await {
            Ok(()) => {
               mark(true);
               write(Level::Info, &format!("hc-stereo-mode: studio (was {save})"));
               Some("Stereo Mode ON - suppression off, stereo mic live")
            },
            Err(err) => {
               mark(false);
               forget();
               failed("could not switch your mic to studio", &err);
               None
            },
         }
      },
      Step::Restore { profile } => match set_profile(&profile).await {
         Ok(()) => {
            mark(false);
            forget();
            write(Level::Info, &format!("hc-stereo-mode: {profile} again"));
            Some("Stereo Mode OFF - your normal voice settings are restored")
         },
         Err(err) => {
            mark(true);
            failed("could not put your saved voice profile back", &err);
            None
         },
      },
      Step::MarkOn => {
         mark(true);
         Some("Stereo mode on: your mic was already on no voice processing")
      },
      Step::MarkOff => {
         mark(false);
         forget();
         Some("Stereo mode off: your mic had already left the studio profile")
      },
      Step::NothingSaved => {
         mark(false);
         forget();
         toast("Stereo Mode: no saved voice profile to put back. Pick one in Voice & Video.");
         None
      },
   };
   if let Some(note) = note
      && options.announce
   {
      toast(note);
   }
   place_button(&Options::load());
}

/// Runs [`go`] unless a switch is already running.
async fn switch(want_on: bool) {
   if BUSY.replace(true) {
      return;
   }
   go(want_on).await;
   BUSY.set(false);
}

struct StereoMode;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   enabled: false,
   description: "A button by your name that switches your mic between stereo with no voice processing and your normal voice settings",
   version: "0.1.1",
   author: "HaloCord (from HaloCord's StereoMode)",
)]
impl Plugin for StereoMode {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      if options.stereo_mode
         && let Ok(current) = profiles().await
         && current.current != logic::STUDIO
      {
         mark(false);
         forget();
      }
      place_button(&Options::load());
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      match key {
         OptionsKey::StereoMode => switch(options.stereo_mode).await,
         OptionsKey::Button => place_button(&options),
         OptionsKey::Saved | OptionsKey::Announce => {},
      }
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      if tag != BUTTON || !matches!(event, UiEvent::Press) {
         return;
      }
      switch(!Options::load().stereo_mode).await;
   }
}
