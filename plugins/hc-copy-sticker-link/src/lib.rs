use std::cell::RefCell;

use hcs_logic::{
   Separator,
   StickerFormat,
};
use sunbird::plugin::{
   entities::{
      Message,
      StickerFormat as Format,
   },
   ui::{
      Action,
      Choice,
      MessageAction,
      add_message_action,
      copy,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "label",
      title = "Menu row label",
      description = "The text of the row on a message's menu",
      default = "Copy Sticker Link"
   )]
   label: String,
   #[setting(
      key = "size",
      title = "Picture size",
      description = "Pixels across, rounded to 16, 32, 64 up to 4096. 0 copies the plain link",
      default = 320.0
   )]
   size:  f64,
   #[setting(
      key = "toast",
      title = "Say when copied",
      description = "Show a short note after the link is copied",
      default = true
   )]
   toast: bool,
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

const fn format(format: Format) -> StickerFormat {
   match format {
      Format::Png => StickerFormat::Png,
      Format::Apng => StickerFormat::Apng,
      Format::Lottie => StickerFormat::Lottie,
      Format::Gif => StickerFormat::Gif,
   }
}

struct CopyStickerLink;

#[sunbird_sdk::plugin(
   name: "Copy Sticker Link",
   platform: "desktop",
   settings: Options,
   grants: [],
   description: "Adds Copy Sticker Link to messages with stickers",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for CopyStickerLink {
   async fn init() -> Result<(), String> {
      add_row(Options::load().label)
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::Label) {
         let _ = add_row(settings.label);
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      !message.sticker_items().is_empty()
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let options = Options::load();
      #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
      let size = (options.size >= 1.0).then(|| options.size.min(4096.0) as u32);
      let links = message
         .sticker_items()
         .into_iter()
         .map(|sticker| hcs_logic::sticker_url(sticker.id, format(sticker.format), size));
      match hcs_logic::join_links(links, Separator::NewLine) {
         Some(text) => {
            copy(&text);
            if options.toast {
               toast("Sticker link copied");
            }
         },
         None => toast("This message has no stickers"),
      }
   }
}
