//! Fix Images Quality (Vencord's FixImagesQuality): chat images load sharp instead of at the
//! smaller size Discord draws them at.
//!
//! Sunbird's `full-images` switch asks for a sharp copy capped to a sensible size, and
//! `original-images` asks for the file as it was uploaded. A Sunbird without `full-images` gets
//! `original-images` for both, as this plugin always did. Windows only for now.

use std::cell::RefCell;

use sunbird::plugin::{
   log::{
      Level,
      write,
   },
   tweaks::{
      Held,
      take,
   },
   ui::UiError,
};

const CAPPED: &str = "full-images";
const ORIGINAL: &str = "original-images";

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "originalImagesInChat",
      title = "Load original images in chat",
      description = "Also load the original image in Chat. Big pictures use more memory and data",
      default = false
   )]
   original: bool,
}

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

/// What a refused switch means for the person reading the log.
fn why(err: UiError) -> String {
   match err {
      UiError::NotFoundInThisBuild => "needs the newer HaloCord build".to_owned(),
      UiError::NotOnThisPlatform => "only works on Windows for now".to_owned(),
      _ => format!("HaloCord refused it ({})", err.name()),
   }
}

fn hold(original: bool) {
   HELD.set(None);
   let held = if original {
      take(ORIGINAL)
   } else {
      match take(CAPPED) {
         Err(UiError::NotFoundInThisBuild) => take(ORIGINAL),
         held => held,
      }
   };
   match held {
      Ok(held) => HELD.set(Some(held)),
      Err(err) => write(
         Level::Warn,
         &format!("fix-images-quality: images stay scaled: {}", why(err)),
      ),
   }
}

struct FixImagesQuality;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [],
   enabled: false,
   description: "Improves quality of images by loading them at full size instead of scaled down",
   version: "0.1.2",
   author: "HaloCord (from Vencord's FixImagesQuality by Nuckyz)",
)]
impl Plugin for FixImagesQuality {
   async fn init() -> Result<(), String> {
      hold(Options::load().original);
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      hold(options.original);
   }
}
