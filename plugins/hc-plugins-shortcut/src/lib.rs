mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
   host::{
      defer,
      sleep,
   },
   types::Place,
   ui::{
      Panel,
      PanelButton,
      UserPanel,
      add_user_panel,
      open_sunbird_settings,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "title",
      title = "Panel text",
      description = "The words on the panel above your name",
      default = "Sunbird"
   )]
   title:    String,
   #[setting(
      key = "subtitle",
      title = "Second line",
      description = "Smaller words under the panel text. Leave empty for none",
      default = "Plugins and their settings"
   )]
   subtitle: String,
   #[setting(
      key = "buttonLabel",
      title = "Button text",
      description = "The words on the button",
      default = "Plugins"
   )]
   label:    String,
   #[setting(
      key = "plugin",
      title = "Open one plugin",
      description = "Type a plugin's name, like hc-top-bar, to open its settings straight away. \
                     Leave empty to open the list of every plugin",
      default = ""
   )]
   plugin:   String,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Tick,
   Open,
}

thread_local! {
   static PANEL: RefCell<Option<UserPanel>> = const { RefCell::new(None) };
   /// Bumped on every start so an older retry loop sees it is stale and ends.
   static RUN: Cell<u64> = const { Cell::new(0) };
}

fn panel(options: &Options) -> Panel {
   Panel {
      image:    None,
      title:    logic::title(&options.title, "Sunbird").to_owned(),
      subtitle: options.subtitle.trim().to_owned(),
      progress: None,
      buttons:  vec![PanelButton {
         tag:    Hook::Open.into(),
         label:  logic::title(&options.label, "Plugins").to_owned(),
         icon:   None,
         active: false,
      }],
   }
}

fn show(options: &Options) {
   let panel = panel(options);
   PANEL.with_borrow_mut(|shown| match shown {
      Some(shown) => shown.update(Some(&panel)),
      None => *shown = add_user_panel(Some(&panel)).ok(),
   });
}

/// Starts a retry loop that adds the panel once the user area exists.
fn start() {
   let run = RUN.get().wrapping_add(1);
   RUN.set(run);
   defer(Hook::Tick.into(), run);
}

/// The user area is not there yet when plugins start, and an add made before it
/// is silently dropped, so the panel is added after the first tick, retried
/// until the host holds it, then left alone (setting changes update it).
async fn settle(id: u64) {
   let mut tries = 0u32;
   loop {
      if RUN.get() != id || PANEL.with_borrow(Option::is_some) {
         return;
      }
      show(&Options::load());
      if PANEL.with_borrow(Option::is_some) {
         return;
      }
      if !logic::retry(tries) {
         return;
      }
      tries = tries.saturating_add(1);
      sleep(logic::retry_wait(tries)).await;
   }
}

struct PluginsShortcut;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   tags: Hook,
   description: "A button above your name that opens the Sunbird plugin list",
   version: "0.1.0",
   author: "Biszare",
)]
impl Plugin for PluginsShortcut {
   async fn init() -> Result<(), String> {
      start();
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      show(&options);
      if PANEL.with_borrow(Option::is_none) {
         start();
      }
   }

   async fn deferred(_tag: Hook, id: u64) {
      settle(id).await;
   }

   async fn ui_event(tag: Hook, event: Event, _place: Place) {
      if tag != Hook::Open || !matches!(event, Event::Press) {
         return;
      }
      let options = Options::load();
      if open_sunbird_settings(logic::target(&options.plugin)).is_err() {
         toast("Plugins Shortcut: couldn't open the plugin settings");
      }
   }
}
