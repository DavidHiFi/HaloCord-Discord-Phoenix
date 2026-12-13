mod logic;

use std::cell::RefCell;

use sunbird::plugin::{
   commands::{
      Command,
      CommandOption,
      CommandShape,
      Invocation,
      OptionKind,
      OptionValue,
      Outcome,
      declare_command,
   },
   discord_write::{
      Upload,
      Write,
      WriteMethod,
      send_multipart,
   },
   host::{
      current_user,
      now,
   },
   log::{
      Level,
      write,
   },
   types::Place,
   ui::{
      Choice,
      choose,
      current_place,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "askFirst",
      title = "Ask before sending",
      description = "Show a yes or no box with the file's name, length and size before it is sent",
      default = true
   )]
   ask_first: bool,
}

thread_local! {
   static COMMAND: RefCell<Option<Command>> = const { RefCell::new(None) };
   static BUSY: RefCell<bool> = const { RefCell::new(false) };
}

fn log(text: &str) {
   write(Level::Warn, &format!("voice-messages: {text}"));
}

fn declare() -> Result<(), String> {
   let options = vec![CommandOption {
      name: "sound".to_owned(),
      description: "The sound to send, a WAV, Ogg or MP3 file".to_owned(),
      kind: OptionKind::Attachment,
      required: true,
      ..Default::default()
   }];
   let command = declare_command(
      0,
      "voicemessage",
      "Send a sound file here as a voice message",
      None,
      &CommandShape::Options(options),
   )
   .map_err(|err| format!("/voicemessage: {err:?}"))?;
   COMMAND.set(Some(command));
   Ok(())
}

async fn confirm(question: String) -> bool {
   let options = vec![
      Choice {
         label:  "Send".to_owned(),
         icon:   None,
         danger: false,
      },
      Choice {
         label:  "Cancel".to_owned(),
         icon:   None,
         danger: false,
      },
   ];
   choose(Some("Voice Messages".to_owned()), Some(question), options).await == Some(0)
}

async fn run(invocation: Invocation, place: Place) -> Result<String, String> {
   let channel = place.channel.ok_or("open the chat to send it to first")?;
   let account = current_user();
   let options = Options::load();
   let file = invocation
      .arguments
      .into_iter()
      .find_map(|argument| match argument.value {
         OptionValue::Attachment(file) => Some(file),
         _ => None,
      })
      .ok_or("no sound was picked")?;
   let kind = logic::Kind::of(&file.bytes).ok_or_else(|| logic::Refusal::NotSound.text())?;
   let decoded = logic::decode(kind, &file.bytes).map_err(|refusal| refusal.text())?;
   let filename = logic::sent_name(&file.filename, kind);
   let size = file.bytes.len();
   let question = logic::question(&filename, &decoded, size);
   let still_here = || current_place().channel == Some(channel) && current_user() == account;
   if options.ask_first {
      if !confirm(question).await {
         return Ok("Nothing was sent.".to_owned());
      }
      if !still_here() {
         return Ok("You left the chat, so nothing was sent.".to_owned());
      }
   }
   toast("Sending the voice message...");
   let request = Write {
      method: WriteMethod::Post,
      path:   format!("/channels/{channel}/messages"),
      body:   Some(logic::payload(&filename, &decoded, now() << 22)),
   };
   let upload = Upload {
      filename,
      content_type: kind.content_type().to_owned(),
      bytes: file.bytes,
   };
   match send_multipart(request, vec![upload]).await {
      Ok(response) if (200..300).contains(&response.status) => {
         Ok("Sent the voice message.".to_owned())
      },
      Ok(response) if response.status == 413 => {
         Err("Discord said it is too big for your upload limit".to_owned())
      },
      Ok(response) => Err(format!("Discord refused it ({})", response.status)),
      Err(err) => Err(err.name().to_owned()),
   }
}

struct VoiceMessages;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   enabled: false,
   warning: "/voicemessage sends the sound you pick to the open chat as you, after asking",
   description: "Voice Messages: /voicemessage sends a sound file here as a voice message",
   version: "0.1.0",
   author: "Halo (from Vencord's VoiceMessages)",
)]
impl Plugin for VoiceMessages {
   async fn init() -> Result<(), String> {
      declare()
   }

   async fn invoked(_tag: u32, invocation: Invocation, place: Place) -> Outcome {
      if BUSY.replace(true) {
         return Outcome::Reply("Still sending the last one; try again in a moment.".to_owned());
      }
      let result = run(invocation, place).await;
      BUSY.set(false);
      // A toast, since Sunbird stops waiting for a command's answer after 10 s.
      match result {
         Ok(done) => toast(&done),
         Err(reason) => {
            log(&reason);
            toast(&format!("Nothing sent: {reason}"));
         },
      }
      Outcome::None
   }
}
