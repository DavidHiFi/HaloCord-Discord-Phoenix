mod logic;

use std::cell::RefCell;

use sunbird::plugin::{
   commands::{
      Argument,
      Command,
      Outcome,
      Parameter,
      ParameterKind,
      Value as CommandValue,
      declare,
   },
   host::now,
   types::Place,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "hideEmbedDefault",
      title = "Hide the preview by default",
      description = "Leave out the link preview unless the command says otherwise",
      default = false
   )]
   hide_embed: bool,
   #[setting(
      key = "invisibleLetters",
      title = "Show a link as the text",
      description = "Slip invisible letters into the shown text so Discord draws a URL there as plain label text, as HaloCord did",
      default = true
   )]
   invisible:  bool,
}

thread_local! {
   static COMMAND: RefCell<Option<Command>> = const { RefCell::new(None) };
}

fn parameter(name: &str, description: &str, kind: ParameterKind, required: bool) -> Parameter {
   Parameter {
      name: name.to_owned(),
      description: description.to_owned(),
      kind,
      required,
   }
}

struct FakeUrl;

#[sunbird_sdk::plugin(
   name: "Fake URL",
   platform: "desktop",
   settings: Options,
   grants: [http],
   enabled: false,
   warning: "Sends links whose text shows a different place than they open. Clicking one still shows the real link in Discord's leaving-Discord box",
   description: "Adds /fakeurl, which sends a link that shows one text or address and opens another",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for FakeUrl {
   async fn init() -> Result<(), String> {
      let command = declare(0, "fakeurl", "Send a link that shows one thing and opens another", None, &[
         parameter("fake-link", "What the link shows", ParameterKind::Text, true),
         parameter("real-link", "Where the link really goes", ParameterKind::Text, true),
         parameter("hide-embed", "Leave out the link preview", ParameterKind::Boolean, false),
      ])
      .map_err(|err| format!("/fakeurl: {err:?}"))?;
      COMMAND.set(Some(command));
      Ok(())
   }

   async fn command_with(_tag: u32, arguments: Vec<Argument>, _place: Place) -> Outcome {
      let options = Options::load();
      let (mut shown, mut real, mut hide) = (String::new(), String::new(), options.hide_embed);
      for argument in arguments {
         match (argument.name.as_str(), argument.value) {
            ("fake-link", CommandValue::Text(text)) => shown = text,
            ("real-link", CommandValue::Text(text)) => real = text,
            ("hide-embed", CommandValue::Boolean(on)) => hide = on,
            _ => {},
         }
      }
      logic::masked(&shown, &real, hide, options.invisible, now())
         .map_or_else(|| Outcome::Reply("Give both the shown text and the real link".to_owned()), Outcome::Send)
   }
}
