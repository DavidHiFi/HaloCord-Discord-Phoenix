//! Always Trust (Vencord's AlwaysTrust): links open without the "Leaving Discord" popup for
//! untrusted domains and without the suspicious file popup.
//!
//! It holds Sunbird's `always-trust` switch while it runs. Sunbird then treats every link's domain
//! as trusted and no download as suspicious. Discord's blocked domain and app link checks still
//! run. A Sunbird without that switch answers `not-found-in-this-build`, and the plugin says it
//! needs the newer Sunbird build instead of failing. The switch is Windows only for now.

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
const TWEAK: &str = "always-trust";

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

struct AlwaysTrust;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [],
   enabled: false,
   description: "Always Trust: links open without the untrusted domain and suspicious file popups",
   version: "0.1.0",
   author: "HaloCord (from Vencord's AlwaysTrust by zt)",
)]
impl Plugin for AlwaysTrust {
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
               &format!("always-trust: link popups stay: {why}"),
            );
         },
      }
      Ok(())
   }
}
