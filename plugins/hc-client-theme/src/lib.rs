mod logic;

use std::cell::RefCell;

use logic::{
   Mode,
   Rgb,
   Wanted,
};
use sunbird::plugin::{
   appearance::{
      Look,
      LookError,
      theme_css,
   },
   log::{
      Level,
      write,
   },
   ui::toast,
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Shade {
   #[choice(value = "auto", label = "Pick from the colour")]
   Auto,
   #[choice(value = "dark", label = "Always dark")]
   Dark,
   #[choice(value = "light", label = "Always light")]
   Light,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "color", title = "Colour", description = "A hex colour like #313338. Discord's backgrounds are made from it", default = "#313338")]
   color:    String,
   #[setting(key = "mode", title = "Light or dark", description = "Which way the other shades step from the colour", default = Shade::Auto)]
   mode:     Shade,
   #[setting(key = "contrast", title = "Shade spread", description = "0 makes every background the same colour, 100 steps them far apart", default = 50.0)]
   contrast: f64,
   #[setting(key = "text", title = "Tint the text", description = "Also tint normal and muted text to match", default = false)]
   text:     bool,
   #[setting(key = "accent", title = "Tint the accent", description = "Also make the accent colour from it", default = false)]
   accent:   bool,
}

thread_local! {
   static LOOK: RefCell<Option<Look>> = const { RefCell::new(None) };
}

fn apply(options: &Options) {
   LOOK.set(None);
   let Some(base) = Rgb::parse(&options.color) else {
      toast(&format!("Client Theme: \"{}\" is not a colour. Use one like #313338", options.color.trim()));
      return;
   };
   let mode = match options.mode {
      Shade::Auto => Mode::Auto,
      Shade::Dark => Mode::Dark,
      Shade::Light => Mode::Light,
   };
   let wanted = Wanted { mode, contrast: options.contrast, text: options.text, accent: options.accent };
   match theme_css(&logic::css(base, &wanted)) {
      Ok(look) => LOOK.set(Some(look)),
      Err(LookError::NotOnThisPlatform) => write(Level::Info, "hc-client-theme: themes need Sunbird on desktop"),
      Err(LookError::Failed(why)) => write(Level::Warn, &format!("hc-client-theme: {why}")),
   }
}

struct ClientTheme;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   description: "Tints Discord's backgrounds from one colour you pick, like the old client theme test",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for ClientTheme {
   async fn init() -> Result<(), String> {
      apply(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      apply(&options);
   }
}
