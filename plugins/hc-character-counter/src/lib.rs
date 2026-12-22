mod logic;

use std::cell::RefCell;

use logic::Tier;
use sunbird::plugin::{
   discord::get,
   json::Value,
   log::{
      Level,
      write,
   },
   messages::{
      ComposerHook,
      hook_composer_changes,
   },
   types::{
      ComposerText,
      Place,
   },
   ui::{
      Button,
      ButtonStyle,
      Component,
      Mounted,
      Node,
      mount,
   },
};
use sunbird_sdk::Slot;

/// Discord's limit without Nitro, and with full Nitro.
const STANDARD: usize = 2000;
const NITRO: usize = 4000;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "colorEffects",
      title = "Colour effects",
      description = "Colour the counter as you get closer to the character limit",
      default = true
   )]
   color_effects: bool,
}

#[derive(Default)]
struct State {
   _hook: Option<ComposerHook>,
   shown: Option<(Node, Mounted)>,
   last:  Option<ComposerText>,
   nitro: Option<bool>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

async fn has_nitro() -> bool {
   if let Some(known) = STATE.with_borrow(|state| state.nitro) {
      return known;
   }
   let nitro = match get("/users/@me".to_owned()).await {
      Ok(response) if (200..300).contains(&response.status) => Value::parse(&response.body)
         .and_then(|me| me.get("premium_type")?.unsigned())
         .is_some_and(|kind| kind == 2),
      _ => return false,
   };
   STATE.with_borrow_mut(|state| state.nitro = Some(nitro));
   nitro
}

async fn max() -> usize {
   if has_nitro().await { NITRO } else { STANDARD }
}

/// Draws the counter for `box_text`, or takes it away when there is nothing to show.
async fn show(box_text: Option<ComposerText>) {
   let max = max().await;
   let text = box_text.as_ref().map_or("", |shown| shown.text.as_str());
   let count = logic::count(text);
   if count == 0 {
      STATE.with_borrow_mut(|state| state.shown = None);
      return;
   }
   let selected = box_text
      .as_ref()
      .map_or(0, |shown| logic::selected(&shown.text, shown.start, shown.end));
   let tier = if Options::load().color_effects {
      logic::tier(count, max)
   } else {
      Tier::Calm
   };
   let button = Component::Button(Button {
      label:    logic::label(count, selected, max),
      icon:     None,
      style:    if tier == Tier::Full {
         ButtonStyle::Danger
      } else {
         ButtonStyle::Ghost
      },
      active:   tier == Tier::Near,
      disabled: false,
   });
   STATE.with_borrow_mut(|state| {
      if let Some((node, _)) = &state.shown {
         let _ = node.update(&button);
         return;
      }
      let made = Node::create(0, &button).and_then(|node| {
         let mounted = mount(Slot::ComposerActions.name(), &node)?;
         Ok((node, mounted))
      });
      match made {
         Ok(shown) => state.shown = Some(shown),
         Err(err) => write(Level::Info, &format!("hc-character-counter: no counter: {}", err.name())),
      }
   });
}

struct CharacterCounter;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [messages, discord_read],
   description: "Shows how many characters the message has beside the message box, coloured as it nears the limit",
   version: "0.2.0",
   author: "DavidHiFi",
)]
impl Plugin for CharacterCounter {
   async fn init() -> Result<(), String> {
      STATE.with_borrow_mut(|state| state._hook = Some(hook_composer_changes(0)));
      Ok(())
   }

   async fn composer_changed(_tag: u32, composer: ComposerText, _place: Place) {
      STATE.with_borrow_mut(|state| state.last = Some(composer.clone()));
      show(Some(composer)).await;
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      let last = STATE.with_borrow(|state| state.last.clone());
      show(last).await;
   }
}
