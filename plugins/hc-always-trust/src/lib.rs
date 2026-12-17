//! Always Trust (Vencord's AlwaysTrust): links open without the "Leaving Discord" popup for
//! untrusted domains and without the suspicious file popup, each with its own switch.
//!
//! Sunbird's `trust-domains` and `trust-downloads` switches do one popup each. A Sunbird that only
//! has the older `always-trust` gets that while both settings are on. Discord's blocked domain and
//! app link checks still run. Windows only for now.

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

const DOMAINS: &str = "trust-domains";
const DOWNLOADS: &str = "trust-downloads";
const BOTH: &str = "always-trust";

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "domain",
      title = "Trust every domain",
      description = "Remove the untrusted domain popup when opening links",
      default = true
   )]
   domain: bool,
   #[setting(
      key = "file",
      title = "Trust every download",
      description = "Remove the 'Potentially Dangerous Download' popup when opening links",
      default = true
   )]
   file:   bool,
}

thread_local! {
   static HELD: RefCell<Vec<Held>> = const { RefCell::new(Vec::new()) };
}

/// What a refused switch means for the person reading the log.
fn why(err: UiError) -> String {
   match err {
      UiError::NotFoundInThisBuild => "needs the newer Sunbird build".to_owned(),
      UiError::NotOnThisPlatform => "only works on Windows for now".to_owned(),
      _ => format!("Sunbird refused it ({})", err.name()),
   }
}

fn hold(options: &Options) {
   HELD.take();
   let wanted = [(options.domain, DOMAINS), (options.file, DOWNLOADS)];
   let held: Result<Vec<Held>, UiError> =
      wanted.into_iter().filter(|(on, _)| *on).map(|(_, name)| take(name)).collect();
   let held = match held {
      Err(UiError::NotFoundInThisBuild) if options.domain && options.file => {
         take(BOTH).map(|held| vec![held])
      },
      held => held,
   };
   match held {
      Ok(held) => HELD.set(held),
      Err(err) => write(
         Level::Warn,
         &format!("always-trust: link popups stay: {}", why(err)),
      ),
   }
}

struct AlwaysTrust;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [],
   enabled: false,
   description: "Removes the annoying untrusted domain and suspicious file popup",
   version: "0.1.1",
   author: "HaloCord (from Vencord's AlwaysTrust by zt)",
)]
impl Plugin for AlwaysTrust {
   async fn init() -> Result<(), String> {
      hold(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      hold(&options);
   }
}
