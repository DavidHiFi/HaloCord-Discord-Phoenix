mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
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

const OPEN: u32 = 1;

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

thread_local! {
   static PANEL: RefCell<Option<UserPanel>> = const { RefCell::new(None) };
}

fn panel(options: &Options) -> Panel {
   Panel {
      image:    None,
      title:    logic::title(&options.title, "Sunbird").to_owned(),
      subtitle: options.subtitle.trim().to_owned(),
      progress: None,
      buttons:  vec![PanelButton {
         tag:    OPEN,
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

struct PluginsShortcut;

#[sunbird_sdk::plugin(
   name: "Plugins Shortcut",
   platform: "desktop",
   settings: Options,
   description: "A button above your name that opens the Sunbird plugin list",
   version: "0.1.0",
   author: "Biszare",
)]
impl Plugin for PluginsShortcut {
   async fn init() -> Result<(), String> {
      show(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      show(&options);
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag != OPEN || !matches!(event, Event::Press) {
         return;
      }
      let options = Options::load();
      if open_sunbird_settings(logic::target(&options.plugin)).is_err() {
         toast("Plugins Shortcut: couldn't open the plugin settings");
      }
   }
}
