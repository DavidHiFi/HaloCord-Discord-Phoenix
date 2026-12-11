mod logic;

use std::cell::RefCell;

use logic::Format;
use sunbird::plugin::{
   discord::get,
   json::Value,
   ui::{
      Action,
      Choice,
      MenuAction,
      MenuTarget,
      add_menu_action,
      copy,
      current_place,
      toast,
   },
};

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum Style {
   #[choice(value = "labelled", label = "Primary-color #..., Secondary-Color #...")]
   Labelled,
   #[choice(value = "hex", label = "#..., #...")]
   Hex,
   #[choice(value = "rgb", label = "rgb(...), rgb(...)")]
   Rgb,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "label",
      title = "Menu row label",
      description = "The text of the row on a person's right-click menu",
      default = "Copy Profile Colors"
   )]
   label:  String,
   #[setting(
      key = "format",
      title = "Format",
      description = "How the two colours are written when copied",
      default = Style::Labelled
   )]
   format: Style,
   #[setting(
      key = "serverProfile",
      title = "Prefer server profile",
      description = "In a server, copy the colours of the person's server profile when they set one",
      default = true
   )]
   server: bool,
   #[setting(
      key = "toast",
      title = "Say when copied",
      description = "Show a short note after the colours are copied, or when there are none",
      default = true
   )]
   toast:  bool,
}

thread_local! {
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
}

fn add_row(label: String) -> Result<(), String> {
   ROW.set(None);
   let row = MenuAction {
      row:         Choice {
         label,
         icon: None,
         danger: false,
      },
      priority:    0,
      conditional: false,
      children:    Vec::new(),
   };
   let action =
      add_menu_action(0, MenuTarget::User, &row).map_err(|err| format!("menu row: {}", err.name()))?;
   ROW.set(Some(action));
   Ok(())
}

/// The first two `theme_colors` under `key` in a profile.
fn colors(profile: &Value, key: &str) -> Option<(u32, u32)> {
   let list = profile.get(key)?.get("theme_colors")?.items();
   let mut colors = list.iter().filter_map(|color| u32::try_from(color.unsigned()?).ok());
   Some((colors.next()?, colors.next()?))
}

fn say(text: &str) {
   if Options::load().toast {
      toast(text);
   }
}

struct CopyProfileColors;

#[sunbird_sdk::plugin(
   name: "Copy Profile Colors",
   platform: "desktop",
   settings: Options,
   grants: [discord_read],
   description: "Adds Copy Profile Colors to a person's right-click menu, copying the two colours of their profile theme",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for CopyProfileColors {
   async fn init() -> Result<(), String> {
      add_row(Options::load().label)
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::Label) {
         let _ = add_row(settings.label);
      }
   }

   async fn menu_action(_tag: u32, _child: Option<u32>, _target: MenuTarget, id: u64) {
      let options = Options::load();
      let guild = options.server.then(|| current_place().guild).flatten();
      // The same read Discord makes when a profile opens.
      let path = match guild {
         Some(guild) => format!("/users/{id}/profile?guild_id={guild}"),
         None => format!("/users/{id}/profile"),
      };
      let profile = match get(path).await {
         Ok(response) if response.status == 200 => Value::parse(&response.body),
         Ok(response) => {
            say(&format!("Could not read the profile (HTTP {})", response.status));
            return;
         },
         Err(err) => {
            say(&format!("Could not read the profile: {}", err.name()));
            return;
         },
      };
      let Some(profile) = profile else {
         say("Could not read the profile");
         return;
      };
      let found = guild
         .and_then(|_| colors(&profile, "guild_member_profile"))
         .or_else(|| colors(&profile, "user_profile"));
      let Some((primary, secondary)) = found else {
         say("No profile colours found");
         return;
      };
      let format = match options.format {
         Style::Labelled => Format::Labelled,
         Style::Hex => Format::Hex,
         Style::Rgb => Format::Rgb,
      };
      copy(&logic::text(primary, secondary, format));
      say("Profile colours copied");
   }
}
