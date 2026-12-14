//! Image Zoom (Vencord's ImageZoom): the mouse wheel zooms an opened picture around the pointer,
//! without holding Ctrl. Ctrl with the wheel moves a zoomed picture, which the wheel alone did.
//!
//! It holds Sunbird's `viewer-wheel-zoom` switch while it runs. A Sunbird without that switch
//! answers `not-found-in-this-build`, and the plugin says it needs the newer Sunbird build instead
//! of failing. The switch is Windows only for now. Vencord's round lens is not here.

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
use sunbird_sdk::Tweak;

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

struct ImageZoom;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [],
   enabled: false,
   description: "Image Zoom: the mouse wheel zooms an opened picture without holding Ctrl",
   version: "0.1.0",
   author: "HaloCord (from Vencord's ImageZoom by Aria)",
)]
impl Plugin for ImageZoom {
   async fn init() -> Result<(), String> {
      match take(Tweak::ViewerWheelZoom.name()) {
         Ok(held) => HELD.set(Some(held)),
         Err(err) => {
            let why = match err {
               UiError::NotFoundInThisBuild => "needs the newer Sunbird build".to_owned(),
               UiError::NotOnThisPlatform => "only works on Windows for now".to_owned(),
               _ => format!("Sunbird refused it ({})", err.name()),
            };
            write(
               Level::Warn,
               &format!("image-zoom: the wheel works as before: {why}"),
            );
         },
      }
      Ok(())
   }
}
