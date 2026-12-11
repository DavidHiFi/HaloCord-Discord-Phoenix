mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::{
   messages_handler::Verdict,
   ui_handler,
};
use logic::{
   MARKS,
   Rules,
   Style,
};
use sunbird::plugin::{
   log::{
      Level,
      write,
   },
   messages::{
      SendHook,
      hook_send,
   },
   types::Place,
   ui::{
      Button,
      ButtonStyle,
      Choice,
      Component,
      Mounted,
      Node,
      choose,
      insert_composer,
      mount,
   },
};
use sunbird_sdk::Slot;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "superscript",
      title = "^^Superscript^^",
      description = "Text between ^^ marks goes out in small raised letters",
      default = true
   )]
   superscript: bool,
   #[setting(
      key = "smallCaps",
      title = "%%Small capitals%%",
      description = "Text between %% marks goes out in small capitals",
      default = true
   )]
   small_caps:  bool,
   #[setting(
      key = "fullwidth",
      title = "##Fullwidth##",
      description = "Text between ## marks goes out in wide letters",
      default = true
   )]
   fullwidth:   bool,
   #[setting(
      key = "upsideDown",
      title = "&&Upside down&&",
      description = "Text between && marks goes out flipped and reversed",
      default = true
   )]
   upside_down: bool,
   #[setting(
      key = "mixed",
      title = "==Mixed caps==",
      description = "Text between == marks goes out in alternating capitals",
      default = true
   )]
   mixed:       bool,
   #[setting(
      key = "leet",
      title = "++Leet++",
      description = "Text between ++ marks goes out in leet speak",
      default = true
   )]
   leet:        bool,
   #[setting(
      key = "thick",
      title = "$$Thick$$",
      description = "Text between $$ marks goes out in thick strokes",
      default = true
   )]
   thick:       bool,
   #[setting(
      key = "firstCaps",
      title = "--First Letters Big--",
      description = "Text between -- marks gets a capital on each word",
      default = true
   )]
   first_caps:  bool,
   #[setting(
      key = "upper",
      title = ">>Upper case>>",
      description = "Text between >> marks goes out in capitals",
      default = true
   )]
   upper:       bool,
   #[setting(
      key = "lower",
      title = "<<Lower case<<",
      description = "Text between << marks goes out in small letters",
      default = true
   )]
   lower:       bool,
   #[setting(
      key = "skipCode",
      title = "Leave code alone",
      description = "Marks inside backticks stay as typed",
      default = true
   )]
   skip_code:   bool,
   #[setting(
      key = "escapes",
      title = "Backslash keeps marks",
      description = "A backslash in front of a pair of marks sends the marks as typed",
      default = true
   )]
   escapes:     bool,
   #[setting(
      key = "showButton",
      title = "Message box button",
      description = "A button beside the message box that puts a pair of marks in for you",
      default = true
   )]
   show_button: bool,
   #[setting(
      key = "placeholder",
      title = "Button's sample text",
      description = "The word the button puts between the marks, ready to type over",
      default = "text"
   )]
   placeholder: String,
}

impl Options {
   fn rules(&self) -> Rules {
      Rules {
         on:        [
            self.superscript,
            self.small_caps,
            self.fullwidth,
            self.upside_down,
            self.mixed,
            self.leet,
            self.thick,
            self.first_caps,
            self.upper,
            self.lower,
         ],
         skip_code: self.skip_code,
         escapes:   self.escapes,
      }
   }
}

struct State {
   rules:  Rules,
   _send:  SendHook,
   button: Option<Mounted>,
}

thread_local! {
   static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn button(show: bool) -> Option<Mounted> {
   if !show {
      return None;
   }
   let made = Node::create(0, &Component::Button(Button {
      label:    "Aa".to_owned(),
      icon:     None,
      style:    ButtonStyle::Ghost,
      active:   false,
      disabled: false,
   }))
   .and_then(|node| mount(Slot::ComposerActions.name(), &node));
   made
      .inspect_err(|err| {
         write(Level::Info, &format!("hc-better-formatting: no button: {}", err.name()));
      })
      .ok()
}

fn label(style: Style) -> &'static str {
   match style {
      Style::Superscript => "Superscript",
      Style::SmallCaps => "Small capitals",
      Style::Fullwidth => "Fullwidth",
      Style::UpsideDown => "Upside down",
      Style::Mixed => "Mixed caps",
      Style::Leet => "Leet",
      Style::Thick => "Thick",
      Style::FirstCaps => "First Letters Big",
      Style::Upper => "Upper case",
      Style::Lower => "Lower case",
   }
}

async fn pick_style() {
   let options = Options::load();
   let rules = options.rules();
   let offered: Vec<(Style, &str)> = MARKS
      .iter()
      .zip(rules.on)
      .filter_map(|(pair, on)| on.then_some(*pair))
      .collect();
   let rows = offered
      .iter()
      .map(|(style, _)| Choice {
         label:  logic::restyle(*style, label(*style)),
         icon:   None,
         danger: false,
      })
      .collect();
   let Some(picked) = choose(Some("Better formatting".to_owned()), None, rows).await else {
      return;
   };
   let Some((_, pair)) = usize::try_from(picked).ok().and_then(|at| offered.get(at)) else {
      return;
   };
   if let Err(err) = insert_composer(&format!("{pair}{}{pair}", options.placeholder)) {
      write(Level::Info, &format!("hc-better-formatting: insert: {}", err.name()));
   }
}

struct BetterFormatting;

#[sunbird_sdk::plugin(
   name: "Better Formatting",
   platform: "desktop",
   settings: Options,
   grants: [messages],
   description: "Write ^^small^^, %%caps%%, ##wide##, &&flip&& and more: the text between the marks goes out in that style",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for BetterFormatting {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      STATE.set(Some(State {
         rules:  options.rules(),
         _send:  hook_send(0),
         button: button(options.show_button),
      }));
      Ok(())
   }

   fn send(_tag: u32, text: String, _place: Place) -> Verdict {
      STATE
         .with_borrow(|state| logic::rewrite(&text, &state.as_ref()?.rules))
         .map_or(Verdict::Keep, Verdict::Replace)
   }

   async fn ui_event(_tag: u32, event: ui_handler::Event, _place: Place) {
      if matches!(event, ui_handler::Event::Press) {
         pick_style().await;
      }
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      STATE.with_borrow_mut(|state| {
         if let Some(state) = state {
            state.rules = options.rules();
            if options.show_button != state.button.is_some() {
               state.button = button(options.show_button);
            }
         }
      });
   }
}
