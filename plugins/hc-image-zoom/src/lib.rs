//! Image Zoom (Vencord's ImageZoom): the mouse wheel zooms an opened picture around the pointer,
//! without holding Ctrl. Ctrl with the wheel moves a zoomed picture, which the wheel alone did.
//!
//! It holds Sunbird's `viewer-wheel-zoom` switch while it runs, and a `viewer-zoom-speed` one when
//! the speed or direction is not Discord's. A Sunbird without a switch answers
//! `not-found-in-this-build`, and the plugin says it needs the newer Sunbird build instead of
//! failing. The switches are Windows only for now. Vencord's round lens is not here.

mod logic;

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

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "invertScroll",
      title = "Wheel up zooms in",
      description = "Off turns the wheel around, so down zooms in",
      default = true
   )]
   up_zooms_in: bool,
   #[setting(
      key = "zoomSpeed",
      title = "Zoom speed",
      description = "How far one wheel notch zooms, 0.1 to 5. 0.5 is Discord's own speed",
      default = 0.5
   )]
   speed:       f64,
}

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
   static SPEED: RefCell<Option<Held>> = const { RefCell::new(None) };
}

/// Takes a switch, or logs why the wheel works without it.
fn hold(name: &str) -> Option<Held> {
   take(name)
      .inspect_err(|err| {
         let why = match err {
            UiError::NotFoundInThisBuild => "needs the newer HaloCord build".to_owned(),
            UiError::NotOnThisPlatform => "only works on Windows for now".to_owned(),
            _ => format!("HaloCord refused it ({})", err.name()),
         };
         write(Level::Warn, &format!("image-zoom: no {name}: {why}"));
      })
      .ok()
}

fn set_speed(options: &Options) {
   // The old switch goes first: two speeds held at once would fight.
   SPEED.set(None);
   SPEED.set(logic::speed_switch(options.speed, options.up_zooms_in).and_then(|name| hold(&name)));
}

struct ImageZoom;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [],
   enabled: false,
   description: "Image Zoom: the mouse wheel zooms an opened picture without holding Ctrl",
   version: "0.2.1",
   author: "HaloCord (from Vencord's ImageZoom by Aria)",
)]
impl Plugin for ImageZoom {
   async fn init() -> Result<(), String> {
      HELD.set(hold(Tweak::ViewerWheelZoom.name()));
      set_speed(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      set_speed(&options);
   }
}
