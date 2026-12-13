//! Volume Booster (Vencord's VolumeBooster idea, after Sunbird's own volume-booster by bilgi42):
//! the User Volume slider in a person's menu goes to 400% instead of 200%.
//!
//! It holds Sunbird's `volume-boost` switch while it runs. Discord still saves at most 200%, so
//! Sunbird keeps anything past that itself and plays it as a per-person gain. A Sunbird without
//! that switch answers `not-found-in-this-build`, and the plugin says it needs the newer Sunbird
//! build instead of failing. Stream Volume keeps its 200% top.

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
const TWEAK: &str = "volume-boost";

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

struct VolumeBooster;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [],
   enabled: false,
   description: "Volume Booster: the User Volume slider goes to 400%",
   version: "0.1.0",
   author: "HaloCord (from Vencord's VolumeBooster by Nuckyz)",
)]
impl Plugin for VolumeBooster {
   async fn init() -> Result<(), String> {
      match take(TWEAK) {
         Ok(held) => HELD.set(Some(held)),
         Err(err) => {
            let why = if matches!(err, UiError::NotFoundInThisBuild) {
               "needs the newer Sunbird build".to_owned()
            } else {
               format!("Sunbird refused it ({})", err.name())
            };
            write(
               Level::Warn,
               &format!("volume-booster: User Volume stays at 200%: {why}"),
            );
         },
      }
      Ok(())
   }
}
