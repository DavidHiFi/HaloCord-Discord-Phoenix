//! Fix Images Quality (Vencord's FixImagesQuality): chat images load at the size they were
//! uploaded at instead of the smaller size Discord draws them at.
//!
//! It holds Sunbird's `original-images` switch while it runs. Sunbird then leaves the width and
//! height out of the image addresses Discord asks its media server for, so the server sends each
//! image as it was uploaded. Images of unknown size load as before. A Sunbird without that switch
//! answers `not-found-in-this-build`, and the plugin says it needs the newer Sunbird build instead
//! of failing. The switch is Windows only for now.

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

/// Sunbird's switch name, spelled out so this builds against an SDK that does not list it yet.
const TWEAK: &str = "original-images";

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

struct FixImagesQuality;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [],
   enabled: false,
   description: "Fix Images Quality: chat images load at the size they were uploaded at",
   version: "0.1.0",
   author: "HaloCord (from Vencord's FixImagesQuality by Nuckyz)",
)]
impl Plugin for FixImagesQuality {
   async fn init() -> Result<(), String> {
      match take(TWEAK) {
         Ok(held) => HELD.set(Some(held)),
         Err(err) => {
            let why = match err {
               UiError::NotFoundInThisBuild => "needs the newer Sunbird build".to_owned(),
               UiError::NotOnThisPlatform => "only works on Windows for now".to_owned(),
               _ => format!("Sunbird refused it ({})", err.name()),
            };
            write(
               Level::Warn,
               &format!("fix-images-quality: images stay scaled: {why}"),
            );
         },
      }
      Ok(())
   }
}
