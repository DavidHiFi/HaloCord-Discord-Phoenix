mod logic;

use std::cell::RefCell;

use logic::Action;
use sunbird::plugin::{
   entities::Message,
   host::current_user,
   log::{
      Level,
      write,
   },
   ui::{
      Gesture,
      Mounted,
      TapModifier,
      add_double_tap_with_modifier,
   },
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Modifier {
   #[choice(value = "none", label = "None")]
   None,
   #[choice(value = "ctrl", label = "Ctrl")]
   Ctrl,
   #[choice(value = "shift", label = "Shift")]
   Shift,
}

impl Modifier {
   const fn tap(self) -> Option<TapModifier> {
      match self {
         Self::None => None,
         Self::Ctrl => Some(TapModifier::Ctrl),
         Self::Shift => Some(TapModifier::Shift),
      }
   }
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "reply",
      title = "Double-click to reply",
      description = "Double-click someone else's message to start a reply to it",
      default = true
   )]
   reply:    bool,
   #[setting(
      key = "editOwn",
      title = "Double-click to edit your own",
      description = "Double-click your own message to edit it",
      default = true
   )]
   edit_own: bool,
   #[setting(
      key = "modifier",
      title = "Hold a key",
      description = "Only act when this key is held during the double-click. Desktop only.",
      default = Modifier::None
   )]
   modifier: Modifier,
}

const TAP: u32 = 1;

thread_local! {
   static TAPS: RefCell<Option<Mounted>> = const { RefCell::new(None) };
}

fn place(modifier: Modifier) {
   TAPS.set(None);
   match add_double_tap_with_modifier(TAP, modifier.tap()) {
      Ok(mounted) => TAPS.set(Some(mounted)),
      Err(err) => write(Level::Info, &format!("hc-message-click-actions: no double-click hook: {}", err.name())),
   }
}

struct MessageClickActions;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [],
   description: "Double-click a message to reply to it, or your own message to edit it",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for MessageClickActions {
   async fn init() -> Result<(), String> {
      place(Options::load().modifier);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::Modifier) {
         place(options.modifier);
      }
   }

   fn double_tapped(_tag: u32, message: &Message) -> Option<Gesture> {
      let options = Options::load();
      let own = current_user().is_some_and(|me| {
         message
            .author()
            .and_then(|author| author.id())
            .is_some_and(|author| author == me)
      });
      match logic::action(own, options.reply, options.edit_own) {
         Some(Action::Reply) => Some(Gesture::Reply),
         Some(Action::Edit) => Some(Gesture::Edit),
         None => None,
      }
   }
}
