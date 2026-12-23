use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
   types::{Icon, Place},
   ui::{
      Button, ButtonStyle, Component, Mounted, Node, Panel, PanelButton, UserPanel,
      add_user_panel, mount, open_sunbird_settings, toast,
   },
};
use sunbird_sdk::Slot;

const PANEL: u32 = 1;
const ACCOUNT: u32 = 2;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showAccountShortcut",
      title = "Plugins in the account panel",
      description = "Put the shortcut beside the account controls. Turn this off to use the separate panel above them",
      default = true
   )]
   show_account_shortcut: bool,
   #[setting(key = "title", title = "Panel text", description = "Heading above the button", default = "HaloCord")]
   title: String,
   #[setting(key = "subtitle", title = "Second line", description = "Leave blank to hide", default = "Plugins and their settings")]
   subtitle: String,
   #[setting(key = "buttonLabel", title = "Button text", description = "Label for the shortcut", default = "Plugins")]
   button: String,
   #[setting(key = "plugin", title = "Open one plugin", description = "Enter a plugin ID or leave blank for the full list", default = "")]
   target: String,
}

enum Placement {
   Panel { _panel: UserPanel },
   Account { _mount: Mounted, _node: Node },
}

thread_local! {
   static SHORTCUT: RefCell<Option<Placement>> = const { RefCell::new(None) };
}

fn render(options: Options) -> Result<(), String> {
   SHORTCUT.set(None);
   if options.show_account_shortcut {
      let label = if options.button.trim().is_empty() { "Plugins" } else { options.button.as_str() };
      let button = Component::Button(Button {
         label: label.to_owned(),
         icon: Some(Icon::Mana("PuzzlePiecePlus".to_owned())),
         style: ButtonStyle::Icon,
         active: false,
         disabled: false,
      });
      if let Ok(node) = Node::create(ACCOUNT, &button)
         && let Ok(mounted) = mount(Slot::AccountActions.name(), &node)
      {
         SHORTCUT.set(Some(Placement::Account { _mount: mounted, _node: node }));
         return Ok(());
      }
   }
   let panel = Panel {
      title: options.title,
      subtitle: options.subtitle,
      image: None,
      progress: None,
      buttons: vec![PanelButton { tag: PANEL, label: options.button, icon: None, active: false }],
   };
   let handle = add_user_panel(Some(&panel)).map_err(|e| e.name().to_owned())?;
   SHORTCUT.set(Some(Placement::Panel { _panel: handle }));
   Ok(())
}

struct Shortcut;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [],
   enabled: false,
   description: "Open the HaloCord plugin list or a favourite plugin from your account panel",
   version: "0.1.2",
   author: "DavidHiFi",
)]
impl Plugin for Shortcut {
   async fn init() -> Result<(), String> { render(Options::load()) }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if key != OptionsKey::Target && let Err(error) = render(options) {
         toast(&format!("Could not refresh the shortcut ({error})"));
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      let current = SHORTCUT.with_borrow(|shortcut| {
         matches!((tag, shortcut), (PANEL, Some(Placement::Panel { .. })) | (ACCOUNT, Some(Placement::Account { .. })))
      });
      if !current || !matches!(event, Event::Press) {
         return;
      }
      let options = Options::load();
      let target = options.target.trim();
      if open_sunbird_settings((!target.is_empty()).then_some(target)).is_err() {
         toast("Could not open the requested plugin settings");
      }
   }
}
