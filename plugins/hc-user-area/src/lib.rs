mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
   log::{
      Level,
      write,
   },
   types::{
      Icon,
      Place,
   },
   ui::{
      AccountLayout,
      Button,
      ButtonStyle,
      Component,
      Mounted,
      Node,
      arrange_account_buttons,
      mount,
      open_sunbird_settings,
      toast,
   },
};
use sunbird_sdk::Slot;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "order",
      title = "Button order",
      description = "The buttons by your name, left to right and row by row, split by commas. Each \
                     name only has to match the start of a button's label, like Fake mute for \
                     Fake mute: on. Buttons not named here come last. Clear it to get the old \
                     order back",
      default = "Hide game activity, Show game activity, Random voice, Fake user, Anti move, \
                 Stereo mode, Fake mute, Fake deafen, Fake camera, Force mono, Solo, Off the \
                 radar, Mic test, Stop mic test, Stream enhancer, Panel layout, Stereo guard, Mic \
                 spam guard"
   )]
   order:      String,
   #[setting(
      key = "hidden",
      title = "Hidden buttons",
      description = "Buttons not to show, named the same way, split by commas",
      default = ""
   )]
   hidden:     String,
   #[setting(
      key = "perRow",
      title = "Buttons per row",
      description = "How many buttons go in each row above your name. 0 keeps them in one line \
                     next to Mute, in your order",
      default = 4.0
   )]
   per_row:    f64,
   #[setting(
      key = "rowsFirst",
      title = "Rows on top",
      description = "Put the rows above other plugins' panels, like Lyrics Status. Off puts them \
                     below those panels",
      default = true
   )]
   rows_first: bool,
   #[setting(
      key = "size",
      title = "Button size",
      description = "Each button's square, in pixels, from 16 to 64",
      default = 48.0
   )]
   size:       f64,
   #[setting(
      key = "iconSize",
      title = "Icon size",
      description = "The icon inside each button, in pixels, up to the button size",
      default = 24.0
   )]
   icon:       f64,
   #[setting(
      key = "gap",
      title = "Gap",
      description = "Space between buttons and between rows, in pixels, up to 32",
      default = 10.0
   )]
   gap:        f64,
   #[setting(
      key = "padding",
      title = "Padding",
      description = "Space around the rows, in pixels, up to 32",
      default = 8.0
   )]
   padding:    f64,
   #[setting(
      key = "radius",
      title = "Corner roundness",
      description = "Each button's corners, in pixels, up to half the button size",
      default = 8.0
   )]
   radius:     f64,
   #[setting(
      key = "fillColour",
      title = "Button background",
      description = "The colour behind each button (hex, like #000000). Clear it for no background",
      default = "#000000"
   )]
   fill:       String,
   #[setting(
      key = "fillOpacity",
      title = "Background strength",
      description = "How solid the button background is, in percent. 0 hides it",
      default = 22.0
   )]
   opacity:    f64,
   #[setting(
      key = "layoutButton",
      title = "Panel layout button",
      description = "A button by your name that opens these settings",
      default = true
   )]
   button:     bool,
}

impl Options {
   fn layout(&self) -> AccountLayout {
      let order = logic::names(&self.order);
      let sizes = logic::sizes(self.size, self.icon, self.gap, self.padding, self.radius);
      AccountLayout {
         order:      if order.is_empty() { logic::names(logic::OWNER_ORDER) } else { order },
         hidden:     logic::names(&self.hidden),
         per_row:    logic::whole(self.per_row, 0, 16, 4),
         rows_first: self.rows_first,
         size:       sizes.size,
         icon:       sizes.icon,
         gap:        sizes.gap,
         padding:    sizes.padding,
         radius:     sizes.radius,
         fill:       logic::fill(&self.fill, self.opacity),
      }
   }
}

const OPEN: u32 = 1;

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M4 4h7v7H4V4Zm9 0h7v7h-7V4ZM4 13h7v7H4v-7Zm9 0h7v7h-7v-7Z"/></svg>"#;

#[derive(Default)]
struct State {
   layout: Option<Mounted>,
   button: Option<Mounted>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn apply(options: &Options) {
   // The old layout goes first, so dropping it cannot take back the new one.
   STATE.with_borrow_mut(|state| state.layout = None);
   let layout = arrange_account_buttons(&options.layout())
      .inspect_err(|err| write(Level::Info, &format!("hc-user-area: no layout: {}", err.name())))
      .ok();
   let button = options
      .button
      .then(|| {
         Node::create(OPEN, &Component::Button(Button {
            label:    "Panel layout".to_owned(),
            icon:     Some(Icon::Svg(ICON.to_owned())),
            style:    ButtonStyle::Icon,
            active:   false,
            disabled: false,
         }))
         .and_then(|node| mount(Slot::AccountActions.name(), &node))
         .inspect_err(|err| write(Level::Info, &format!("hc-user-area: no button: {}", err.name())))
         .ok()
      })
      .flatten();
   STATE.with_borrow_mut(|state| {
      state.button = None;
      state.layout = layout;
      state.button = button;
   });
}

struct UserArea;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [],
   description: "Puts the buttons by your name in your own order, as rows of square buttons",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for UserArea {
   async fn init() -> Result<(), String> {
      apply(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      apply(&options);
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag == OPEN
         && matches!(event, Event::Press)
         && open_sunbird_settings(Some(env!("CARGO_PKG_NAME"))).is_err()
      {
         toast("User Area: couldn't open its settings");
      }
   }
}
