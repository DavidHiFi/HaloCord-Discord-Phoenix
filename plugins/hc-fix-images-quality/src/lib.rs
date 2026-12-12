mod logic;

use std::cell::RefCell;

use logic::Limits;
use sunbird::plugin::ui::{
   ImageRewrite,
   add_image_rewrite,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "fullResolution",
      title = "Full resolution everywhere",
      description = "Load every picture at its full size. Uses more memory on big pictures",
      default = false
   )]
   full:          bool,
   #[setting(
      key = "maxPixels",
      title = "Largest picture size",
      description = "The most pixels a picture in chat may have (width times height); bigger \
                     ones are made smaller",
      default = 2400000.0
   )]
   max_pixels:    f64,
   #[setting(
      key = "alwaysPlayGifs",
      title = "Always play GIFs",
      description = "Keep GIFs playing even where Discord pauses them. May cause lag",
      default = false
   )]
   always_play:   bool,
}

impl Options {
   fn limits(&self) -> Limits {
      Limits {
         full_resolution:  self.full,
         max_pixels:       if self.max_pixels.is_finite() && self.max_pixels >= 1000.0 {
            self.max_pixels
         } else {
            2_400_000.0
         },
         always_play_gifs: self.always_play,
      }
   }
}

thread_local! {
   /// Held so the rewriter stays up; dropping it takes it down.
   static REWRITE: RefCell<Option<ImageRewrite>> = const { RefCell::new(None) };
}

struct FixImagesQuality;

#[sunbird_sdk::plugin(
   settings: Options,
   description: "Loads pictures at a sharper size than Discord's shrunken copy",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for FixImagesQuality {
   async fn init() -> Result<(), String> {
      let rewrite = add_image_rewrite(0).map_err(|err| format!("no image rewriting: {err:?}"))?;
      REWRITE.with_borrow_mut(|held| *held = Some(rewrite));
      Ok(())
   }

   fn image_rewrite(_tag: u32, url: &str) -> Option<String> {
      logic::rewrite(url, &Options::load().limits())
   }
}
