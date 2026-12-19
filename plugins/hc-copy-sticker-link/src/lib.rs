use std::cell::RefCell;

use hcs_logic::{Separator, StickerFormat};
use sunbird::plugin::{
   entities::{Message, StickerFormat as Format, StickerItem},
   ui::{Action, Choice, MessageAction, add_message_action, choose, copy, open_url, toast},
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
      default = 512.0
   )]
   size: f64,
   #[setting(
      key = "toast",
      title = "Say when copied",
      description = "Show a short note after the link is copied",
      default = true
   )]
   toast: bool,
   #[setting(
      key = "open",
      title = "Open Sticker Link",
      description = "Show a menu row to open a sticker link in your browser",
      default = true
   )]
   open: bool,
}

const COPY: u32 = 0;
const OPEN: u32 = 1;

thread_local! {
   static COPY_ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
   static OPEN_ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
}

fn add_row(tag: u32, label: String) -> Result<Action, String> {
   let row = MessageAction {
      row: Choice {
         label,
         icon: None,
         danger: false,
      },
      priority: 0,
      conditional: true,
      children: Vec::new(),
   };
   add_message_action(tag, &row).map_err(|err| format!("message row: {}", err.name()))
}

const fn format(format: Format) -> StickerFormat {
   match format {
      Format::Png => StickerFormat::Png,
      Format::Apng => StickerFormat::Apng,
      Format::Lottie => StickerFormat::Lottie,
      Format::Gif => StickerFormat::Gif,
   }
}

fn message_stickers(message: &Message) -> Vec<StickerItem> {
   let mut stickers = message.sticker_items();
   if let Some(snapshot) = message.snapshots().into_iter().next() {
      stickers.extend(snapshot.sticker_items());
   }
   stickers
}

fn sticker_link(id: u64, kind: StickerFormat, size: Option<u32>) -> String {
   let mut url = hcs_logic::sticker_url(id, kind, size);
   if size.is_some() && !matches!(kind, StickerFormat::Lottie) {
      url.push_str("&lossless=true&animated=true");
   }
   url
}

async fn pick_sticker(stickers: &[StickerItem]) -> Option<&StickerItem> {
   if stickers.len() < 2 {
      return stickers.first();
   }
   let rows = stickers
      .iter()
      .map(|sticker| Choice {
         label: sticker.name.clone(),
         icon: None,
         danger: false,
      })
      .collect();
   let selected = choose(Some("Which sticker?".to_owned()), None, rows).await?;
   stickers.get(selected as usize)
}

struct CopyStickerLink;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [],
   description: "Copies and opens sticker links from messages",
   version: "0.1.1",
   author: "DavidHiFi",
)]
impl Plugin for CopyStickerLink {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      let copy = add_row(COPY, options.label)?;
      let open = options
         .open
         .then(|| add_row(OPEN, "Open Sticker Link".to_owned()))
         .transpose()?;
      COPY_ROW.set(Some(copy));
      OPEN_ROW.set(open);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      match key {
         OptionsKey::Label => {
            if let Ok(row) = add_row(COPY, settings.label) {
               COPY_ROW.set(Some(row));
            }
         }
         OptionsKey::Open => {
            if settings.open {
               if let Ok(row) = add_row(OPEN, "Open Sticker Link".to_owned()) {
                  OPEN_ROW.set(Some(row));
               }
            } else {
               OPEN_ROW.set(None);
            }
         }
         _ => {}
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      !message_stickers(message).is_empty()
   }

   async fn message_action(tag: u32, _child: Option<u32>, message: &Message) {
      let options = Options::load();
      #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
      let size = (options.size >= 1.0).then(|| options.size.min(4096.0) as u32);
      let stickers = message_stickers(message);
      if tag == OPEN {
         if let Some(sticker) = pick_sticker(&stickers).await {
            let url = sticker_link(sticker.id, format(sticker.format), size);
            if open_url(&url).is_err() {
               toast("Couldn't open the sticker link");
            }
         }
         return;
      }
      let links = stickers
         .into_iter()
         .map(|sticker| sticker_link(sticker.id, format(sticker.format), size));
      match hcs_logic::join_links(links, Separator::NewLine) {
         Some(text) => {
            copy(&text);
            if options.toast {
               toast("Sticker link copied");
            }
         }
         None => toast("This message has no stickers"),
      }
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn sized_picture_links_keep_animation_and_use_lossless_media() {
      for (kind, ext) in [
         (StickerFormat::Png, "png"),
         (StickerFormat::Apng, "png"),
         (StickerFormat::Gif, "gif"),
      ] {
         assert_eq!(
            sticker_link(42, kind, Some(320)),
            format!("https://media.discordapp.net/stickers/42.{ext}?size=512&lossless=true&animated=true"),
         );
      }
   }

   #[test]
   fn plain_picture_links_and_lottie_keep_their_canonical_urls() {
      assert_eq!(
         sticker_link(42, StickerFormat::Gif, None),
         "https://media.discordapp.net/stickers/42.gif"
      );
      assert_eq!(
         sticker_link(42, StickerFormat::Lottie, Some(512)),
         "https://discord.com/stickers/42.json"
      );
   }
}
