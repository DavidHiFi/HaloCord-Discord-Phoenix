mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler;
use logic::{
   Shape,
   Tier,
};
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
      composer,
      mount,
      toast,
   },
};
use sunbird_sdk::Slot;

/// Discord's limit without Nitro, and with full Nitro.
const STANDARD: usize = 2000;
const NITRO: usize = 4000;

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Limit {
   #[choice(value = "auto", label = "Match my account (4000 with Nitro)")]
   Auto,
   #[choice(value = "2000", label = "2000")]
   Standard,
   #[choice(value = "4000", label = "4000")]
   Nitro,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "colorEffects",
      title = "Colour effects",
      description = "The counter turns to the accent colour near the limit and red at it",
      default = true
   )]
   color_effects:  bool,
   #[setting(
      key = "nearAt",
      title = "Near the limit at",
      description = "How full the message is, in percent, before the counter turns to the accent colour",
      default = 75.0
   )]
   near_at:        f64,
   #[setting(
      key = "fullAt",
      title = "At the limit at",
      description = "How full the message is, in percent, before the counter turns red",
      default = 90.0
   )]
   full_at:        f64,
   #[setting(
      key = "limit",
      title = "Limit",
      description = "The most characters one message can hold",
      default = Limit::Auto
   )]
   limit:          Limit,
   #[setting(
      key = "showSelected",
      title = "Count the selection",
      description = "While text is selected, its count comes first, as 12/340/2000",
      default = true
   )]
   show_selected:  bool,
   #[setting(
      key = "showMax",
      title = "Show the limit",
      description = "End the count with the limit, as 340/2000",
      default = true
   )]
   show_max:       bool,
   #[setting(
      key = "countDown",
      title = "Count down",
      description = "Show how many characters are left in place of how many are used",
      default = false
   )]
   count_down:     bool,
   #[setting(
      key = "hideWhenEmpty",
      title = "Hide when empty",
      description = "No counter while the message box is empty",
      default = true
   )]
   hide_when_empty: bool,
   #[setting(
      key = "pressForDetails",
      title = "Press for details",
      description = "Pressing the counter shows the characters, words and room left",
      default = true
   )]
   press_for_details: bool,
}

impl Options {
   fn shape(&self) -> Shape {
      Shape {
         selected: self.show_selected,
         max:      self.show_max,
         left:     self.count_down,
      }
   }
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

async fn max(options: &Options) -> usize {
   match options.limit {
      Limit::Standard => STANDARD,
      Limit::Nitro => NITRO,
      Limit::Auto if has_nitro().await => NITRO,
      Limit::Auto => STANDARD,
   }
}

/// Draws the counter for `box_text`, or takes it away when there is nothing to show.
async fn show(box_text: Option<ComposerText>) {
   let options = Options::load();
   let text = box_text.as_ref().map_or("", |shown| shown.text.as_str());
   let count = logic::count(text);
   if count == 0 && options.hide_when_empty {
      STATE.with_borrow_mut(|state| state.shown = None);
      return;
   }
   let max = max(&options).await;
   let selected = box_text
      .as_ref()
      .map_or(0, |shown| logic::selected(&shown.text, shown.start, shown.end));
   let tier = if options.color_effects {
      logic::tier(count, max, options.near_at, options.full_at)
   } else {
      Tier::Calm
   };
   let button = Component::Button(Button {
      label:    logic::label(count, selected, max, options.shape()),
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

async fn details() {
   let options = Options::load();
   let max = max(&options).await;
   let text = composer().map(|shown| shown.text).unwrap_or_default();
   let count = logic::count(&text);
   let words = logic::words(&text);
   let room = if count > max {
      format!("{} over the limit", count - max)
   } else {
      format!("{} left", max - count)
   };
   toast(&format!("{count} characters, {words} words, {room} of {max}"));
}

struct CharacterCounter;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [messages, discord_read],
   description: "Shows how many characters the message has beside the message box, coloured as it nears the limit",
   version: "0.1.1",
   author: "DavidHiFi",
)]
impl Plugin for CharacterCounter {
   async fn init() -> Result<(), String> {
      let initial = composer();
      STATE.with_borrow_mut(|state| {
         state._hook = Some(hook_composer_changes(0));
         state.last = initial.clone();
      });
      show(initial).await;
      Ok(())
   }

   async fn composer_changed(_tag: u32, composer: ComposerText, _place: Place) {
      STATE.with_borrow_mut(|state| state.last = Some(composer.clone()));
      show(Some(composer)).await;
   }

   async fn ui_event(_tag: u32, event: ui_handler::Event, _place: Place) {
      if matches!(event, ui_handler::Event::Press) && Options::load().press_for_details {
         details().await;
      }
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      let last = STATE.with_borrow(|state| state.last.clone());
      show(last).await;
   }
}
