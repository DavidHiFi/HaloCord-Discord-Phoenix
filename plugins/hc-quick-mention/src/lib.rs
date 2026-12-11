use std::cell::RefCell;

use sunbird::plugin::{
   entities::Message,
   ui::{
      Action,
      Choice,
      MessageAction,
      add_message_action,
      insert_composer,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "label",
      title = "Menu row label",
      description = "The text of the row on a message's menu",
      default = "Quick Mention"
   )]
   label: String,
   #[setting(
      key = "space",
      title = "Add a space after",
      description = "Leave a space after the mention so you can keep typing",
      default = true
   )]
   space: bool,
   #[setting(
      key = "bots",
      title = "Show on bot messages",
      description = "Offer the row on messages sent by bots too",
      default = true
   )]
   bots:  bool,
}

thread_local! {
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
}

fn add_row(label: String) -> Result<(), String> {
   ROW.set(None);
   let row = MessageAction {
      row:         Choice {
         label,
         icon: None,
         danger: false,
      },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   };
   let action = add_message_action(0, &row).map_err(|err| format!("message row: {}", err.name()))?;
   ROW.set(Some(action));
   Ok(())
}

struct QuickMention;

#[sunbird_sdk::plugin(
   name: "Quick Mention",
   platform: "desktop",
   settings: Options,
   grants: [],
   description: "Adds Quick Mention to messages, typing the author's mention into your message box",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for QuickMention {
   async fn init() -> Result<(), String> {
      add_row(Options::load().label)
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::Label) {
         let _ = add_row(settings.label);
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      message
         .author()
         .is_some_and(|author| author.id().is_some() && (Options::load().bots || !author.bot()))
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let Some(id) = message.author().and_then(|author| author.id()) else {
         toast("No author on this message");
         return;
      };
      let text = hcs_logic::mention_insert(id, Options::load().space);
      if let Err(err) = insert_composer(&text) {
         toast(&format!("Quick Mention: {}", err.name()));
      }
   }
}
