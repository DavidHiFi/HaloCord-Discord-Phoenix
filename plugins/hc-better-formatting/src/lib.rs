mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::{
   messages_handler::Verdict,
   ui_handler,
};
use logic::{
   MARKDOWN,
   MARKS,
   Markdown,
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
   types::{
      Icon,
      Place,
   },
   ui::{
      Button,
      ButtonStyle,
      Choice,
      Component,
      Mounted,
      Node,
      choose,
      composer,
      current_place,
      insert_composer,
      mount,
      toast,
   },
};
use sunbird_sdk::Slot;

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Location {
   #[choice(value = "chatbar", label = "Beside the message box")]
   ChatBar,
   #[choice(value = "headerbar", label = "In the title bar")]
   HeaderBar,
   #[choice(value = "channeltoolbar", label = "In the channel header")]
   ChannelToolbar,
   #[choice(value = "disabled", label = "Nowhere")]
   Disabled,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "enableWrapperSyntax",
      title = "Marks change the text on send",
      description = "Off, marks like ^^ and %% go out as typed; the button still works",
      default = true
   )]
   wrapper_syntax: bool,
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
      default = false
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
      key = "location",
      title = "Where the button goes",
      description = "Beside the message box, in the title bar, or in the channel header",
      default = Location::ChatBar
   )]
   location:    Location,
   #[setting(
      key = "markdownInMenu",
      title = "Bold, italic and the rest in the menu",
      description = "The button's menu also offers bold, italic, underline, strikethrough, spoiler, code, code block, quote and list",
      default = true
   )]
   markdown:    bool,
   #[setting(
      key = "placeholder",
      title = "Button's sample text",
      description = "Leave this blank to format selected text only",
      default = ""
   )]
   placeholder: String,
}

impl Options {
   fn rules(&self) -> Rules {
      if !self.wrapper_syntax {
         return Rules {
            on: [false; 10],
            ..Rules::default()
         };
      }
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
   place:  Option<(Slot, bool)>,
   button: Option<Mounted>,
}

thread_local! {
   static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Where the button goes and whether the title bar is wanted, or none.
fn place(options: &Options) -> Option<(Slot, bool)> {
   if !options.show_button {
      return None;
   }
   match options.location {
      Location::ChatBar => Some((Slot::ComposerActions, false)),
      Location::HeaderBar => Some((Slot::HeaderActions, true)),
      Location::ChannelToolbar => Some((Slot::HeaderActions, false)),
      Location::Disabled => None,
   }
}

/// The title bar is where HaloCord put header buttons. A Sunbird without that row has the channel
/// header.
fn attach(slot: Slot, title_bar: bool, node: &Node) -> Result<Mounted, sunbird::plugin::ui::UiError> {
   if title_bar && let Ok(mounted) = mount("title-bar", node) {
      return Ok(mounted);
   }
   mount(slot.name(), node)
}

fn button(place: Option<(Slot, bool)>) -> Option<Mounted> {
   let (slot, title_bar) = place?;
   let made = Node::create(0, &Component::Button(Button {
      // The header bar shows the label on hover and draws only Discord's own
      // icons; the message box row shows the label itself.
      label:    if slot == Slot::HeaderActions { "Better formatting" } else { "Aa" }.to_owned(),
      icon:     (slot == Slot::HeaderActions).then(|| Icon::Mana("Text".to_owned())),
      style:    ButtonStyle::Ghost,
      active:   false,
      disabled: false,
   }))
   .and_then(|node| attach(slot, title_bar, &node));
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

fn markdown_label(format: Markdown) -> &'static str {
   match format {
      Markdown::Bold => "Bold",
      Markdown::Italic => "Italic",
      Markdown::Underline => "Underline",
      Markdown::Strikethrough => "Strikethrough",
      Markdown::Spoiler => "Spoiler",
      Markdown::Code => "Code",
      Markdown::CodeBlock => "Code block",
      Markdown::Quote => "Quote",
      Markdown::List => "List",
   }
}

/// One row of the button's menu.
#[derive(Clone, Copy)]
enum Pick {
   Markdown(Markdown),
   Style(Style, &'static str),
}

/// Asks which format to use, then puts it on the selected text, or on the
/// sample word when nothing is selected.
async fn pick_style() {
   let options = Options::load();
   let place = current_place();
   let Some(before) = composer() else {
      return;
   };
   let selected = logic::selection(&before.text, before.start, before.end);
   let mut offered: Vec<Pick> = Vec::new();
   if options.markdown {
      offered.extend(MARKDOWN.iter().map(|format| Pick::Markdown(*format)));
   }
   let on = Options {
      wrapper_syntax: true,
      ..Options::load()
   }
   .rules()
   .on;
   offered.extend(
      MARKS
         .iter()
         .zip(on)
         .filter_map(|((style, pair), on)| on.then_some(Pick::Style(*style, pair))),
   );
   if offered.is_empty() {
      return;
   }
   let rows = offered
      .iter()
      .map(|pick| Choice {
         label:  match pick {
            Pick::Markdown(format) => markdown_label(*format).to_owned(),
            Pick::Style(style, _) => logic::restyle(*style, label(*style)),
         },
         icon:   None,
         danger: false,
      })
      .collect();
   let Some(picked) = choose(Some("Better formatting".to_owned()), None, rows).await else {
      return;
   };
   let Some(pick) = usize::try_from(picked).ok().and_then(|at| offered.get(at)) else {
      return;
   };
   if selected.is_none() && options.placeholder.is_empty() {
      toast("Select the text you want to format first.");
      return;
   }
   if current_place().channel != place.channel {
      return;
   }
   // The picker is asynchronous. Avoid replacing a different draft or range.
   let Some(after) = composer() else {
      return;
   };
   if before.text != after.text || before.start != after.start || before.end != after.end {
      return;
   }
   let text = match (pick, selected) {
      (Pick::Markdown(format), Some(text)) => logic::markdown(*format, &text),
      (Pick::Markdown(format), None) => logic::markdown(*format, &options.placeholder),
      (Pick::Style(style, _), Some(text)) => logic::restyle(*style, &text),
      // With the marks switched off on send, the sample word goes in styled.
      (Pick::Style(style, _), None) if !options.wrapper_syntax => {
         logic::restyle(*style, &options.placeholder)
      },
      (Pick::Style(_, pair), None) => format!("{pair}{}{pair}", options.placeholder),
   };
   if let Err(err) = insert_composer(&text) {
      toast(&format!("Could not format the selection: {}", err.name()));
   }
}

struct BetterFormatting;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [messages],
   description: "Write ^^small^^, %%caps%%, ##wide##, &&flip&& and more, or pick a format from the button for the selected text",
   version: "0.2.3",
   author: "DavidHiFi",
)]
impl Plugin for BetterFormatting {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      let place = place(&options);
      STATE.set(Some(State {
         rules:  options.rules(),
         _send:  hook_send(0),
         place,
         button: button(place),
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
            let place = place(&options);
            if place != state.place {
               state.button = None;
               state.place = place;
               state.button = button(place);
            }
         }
      });
   }
}
