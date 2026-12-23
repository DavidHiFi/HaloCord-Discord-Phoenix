mod logic;

use std::cell::RefCell;

use sunbird::plugin::{
   entities::Message,
   http::open_url,
   ui::{
      Action,
      Choice,
      MessageAction,
      add_message_action,
      choose,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "label",
      title = "Menu label",
      description = "The text of the TIDAL player action on a message",
      default = "Open TIDAL Player"
   )]
   label: String,
}

thread_local! {
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
}

fn add_row(label: String) -> Result<(), String> {
   ROW.set(None);
   let row = MessageAction {
      row: Choice { label, icon: None, danger: false },
      priority: 0,
      conditional: true,
      children: Vec::new(),
   };
   let action = add_message_action(0, &row).map_err(|err| err.name().to_owned())?;
   ROW.set(Some(action));
   Ok(())
}

fn embed_links(message: &Message) -> Vec<String> {
   message.embeds().into_iter().filter_map(|embed| embed.url()).collect()
}

struct TidalEmbeds;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [http],
   description: "Opens the TIDAL player in your browser for an album or track linked in chat",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for TidalEmbeds {
   async fn init() -> Result<(), String> {
      add_row(Options::load().label)
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::Label) {
         let _ = add_row(settings.label);
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      !logic::items(&message.content().unwrap_or_default(), &embed_links(message)).is_empty()
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let content = message.content().unwrap_or_default();
      let embeds = embed_links(message);
      let items = logic::items(&content, &embeds);
      let index = match items.as_slice() {
         [] => return,
         [_] => 0,
         _ => {
            let rows = items.iter().map(|item| Choice {
               label: item.label(),
               icon: None,
               danger: false,
            }).collect();
            let Some(index) = choose(Some("Open which TIDAL link?".to_owned()), None, rows).await
            else { return };
            index as usize
         },
      };

      if let Some(item) = items.get(index)
         && open_url(&item.player_url()).is_err()
      {
         toast("Could not open the TIDAL player");
      }
   }
}
