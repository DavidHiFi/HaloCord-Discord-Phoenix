//! Better GIF Load (TestCord's BetterGifLoad): the GIF picker loads smaller GIFs, so it uses less
//! data and memory.
//!
//! It holds Sunbird's `gif-quality-N` switch while it runs. Sunbird then asks Discord's GIF search
//! for the smaller kind of each GIF: `tiny` at level 1, `nano` at level 2. The setting picks the
//! level, and a change takes effect on the next search. A Sunbird without that switch answers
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
fn tweak(size: Size) -> String {
   let level = match size {
      Size::Small => 1,
      Size::Smallest => 2,
   };
   format!("gif-quality-{level}")
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Size {
   #[choice(value = "small", label = "Small")]
   Small,
   #[choice(value = "smallest", label = "Smallest")]
   Smallest,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "gifQuality",
      title = "GIF size",
      description = "Smallest uses the least data but looks blurry",
      default = Size::Small
   )]
   size: Size,
}

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

fn hold(size: Size) {
   HELD.set(None);
   match take(&tweak(size)) {
      Ok(held) => HELD.set(Some(held)),
      Err(err) => {
         let why = match err {
            UiError::NotFoundInThisBuild => "needs the newer Sunbird build".to_owned(),
            UiError::NotOnThisPlatform => "only works on Windows for now".to_owned(),
            _ => format!("Sunbird refused it ({})", err.name()),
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
   description: "Better GIF Load: the GIF picker loads smaller GIFs",
   version: "0.1.0",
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
