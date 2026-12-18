//! Better GIF Load (TestCord's BetterGifLoad): the GIF picker loads smaller GIFs, so it uses less
//! data and memory.
//!
//! It holds Sunbird's `gif-quality-N` switch while it runs. Sunbird then asks Discord's GIF search
//! for the smaller kind of each GIF: `tiny` at level 1 (Low), `nano` at level 2 (Horrible). High,
//! the original's default, holds nothing, so Discord's own GIFs load. The original's Reasonable
//! (360 pixels) has no Sunbird level yet. A change takes effect on the next search. A Sunbird without that switch answers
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

/// Sunbird's switch name, spelled out so this builds against an SDK that does not list it yet.
fn tweak(size: Size) -> Option<String> {
   let level = match size {
      Size::High => return None,
      Size::Small => 1,
      Size::Smallest => 2,
   };
   Some(format!("gif-quality-{level}"))
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Size {
   #[choice(value = "high", label = "High")]
   High,
   #[choice(value = "small", label = "Low")]
   Small,
   #[choice(value = "smallest", label = "Horrible")]
   Smallest,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "gifQuality",
      title = "GIF quality",
      description = "Lower quality uses less data but looks blurry",
      default = Size::High
   )]
   size: Size,
}

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

fn hold(size: Size) {
   HELD.set(None);
   let Some(tweak) = tweak(size) else {
      return;
   };
   match take(&tweak) {
      Ok(held) => HELD.set(Some(held)),
      Err(err) => {
         let why = match err {
            UiError::NotFoundInThisBuild => "needs the newer HaloCord build".to_owned(),
            UiError::NotOnThisPlatform => "only works on Windows for now".to_owned(),
            _ => format!("HaloCord refused it ({})", err.name()),
         };
         write(
            Level::Warn,
            &format!("better-gif-load: GIFs load as before: {why}"),
         );
      },
   }
}

struct BetterGifLoad;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [],
   enabled: false,
   description: "Change the quality of GIFs in the GIF picker. Improves performance and lowers internet usage.",
   version: "0.1.2",
   author: "HaloCord (from TestCord's BetterGifLoad by Leon135 and nexpid)",
)]
impl Plugin for BetterGifLoad {
   async fn init() -> Result<(), String> {
      hold(Options::load().size);
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      hold(options.size);
   }
}
