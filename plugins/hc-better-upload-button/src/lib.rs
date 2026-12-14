//! Better Upload Button (Vencord's BetterUploadButton): a click on the message box's "+" button
//! opens the file picker, and a right click opens its menu.
//!
//! It holds Sunbird's `upload-button` switch while it runs. A Sunbird without that switch answers
//! `not-found-in-this-build`, and the plugin says it needs the newer Sunbird build instead of
//! failing. The switch is Windows only for now.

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

struct BetterUploadButton;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [],
   enabled: false,
   description: "Better Upload Button: the + button opens the file picker, and a right click opens its menu",
   version: "0.1.0",
   author: "HaloCord (from Vencord's BetterUploadButton by fawn and Ven)",
)]
impl Plugin for BetterUploadButton {
   async fn init() -> Result<(), String> {
      match take(Tweak::UploadButton.name()) {
         Ok(held) => HELD.set(Some(held)),
         Err(err) => {
            let why = match err {
               UiError::NotFoundInThisBuild => "needs the newer Sunbird build".to_owned(),
               UiError::NotOnThisPlatform => "only works on Windows for now".to_owned(),
               _ => format!("Sunbird refused it ({})", err.name()),
            };
            write(
               Level::Warn,
               &format!("better-upload-button: the + button works as before: {why}"),
            );
         },
      }
      Ok(())
   }
}
