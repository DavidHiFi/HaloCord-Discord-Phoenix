use std::cell::RefCell;
use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{types::Place, ui::{Panel, PanelButton, UserPanel, add_user_panel, open_sunbird_settings, toast}};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "title", title = "Panel text", description = "Heading above the button", default = "HaloCord")]
   title: String,
   #[setting(key = "subtitle", title = "Second line", description = "Leave blank to hide", default = "Plugins and their settings")]
   subtitle: String,
   #[setting(key = "buttonLabel", title = "Button text", description = "Label for the shortcut", default = "Plugins")]
   button: String,
   #[setting(key = "plugin", title = "Open one plugin", description = "Enter a plugin ID or leave blank for the full list", default = "")]
   target: String,
}

thread_local! {
   static SHORTCUT: RefCell<Option<UserPanel>> = const { RefCell::new(None) };
}

fn render(options: Options) -> Result<(), String> {
   let panel = Panel {
      title: options.title,
      subtitle: options.subtitle,
      image: None,
      progress: None,
      buttons: vec![PanelButton { tag: 1, label: options.button, icon: None, active: false }],
   };
   let handle = add_user_panel(Some(&panel)).map_err(|e| e.name().to_owned())?;
   SHORTCUT.set(Some(handle));
   Ok(())
}

struct Shortcut;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [],
   enabled: false,
   description: "Open the HaloCord plugin list or a favourite plugin above your account panel",
   version: "0.1.1",
   author: "DavidHiFi",
)]
impl Plugin for Shortcut {
   async fn init() -> Result<(), String> { render(Options::load()) }
   async fn setting_changed(_key: OptionsKey, options: Options) {
      if let Err(error) = render(options) { toast(&format!("Could not refresh the shortcut ({error})")); }
   }
   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag != 1 || !matches!(event, Event::Press) { return; }
      let options = Options::load();
      let target = options.target.trim();
      if open_sunbird_settings((!target.is_empty()).then_some(target)).is_err() {
         toast("Could not open the requested plugin settings");
      }
   }
}
