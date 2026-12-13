mod logic;

use std::cell::RefCell;

use logic::Host;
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
      Write,
      WriteMethod,
      send,
   },
   host::now,
   http::{
      Method,
      Request,
      fetch,
   },
   log::{
      Level,
      write,
   },
   types::Place,
   ui::{
      Choice,
      choose,
      copy,
      current_place,
      insert_composer,
      toast,
   },
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum FileHost {
   #[choice(value = "catbox", label = "Catbox (kept for good, up to 200 MB)")]
   Catbox,
   #[choice(value = "litterbox", label = "Litterbox (kept for a while, up to 1 GB)")]
   Litterbox,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Keep {
   #[choice(value = "1h", label = "1 hour")]
   Hour,
   #[choice(value = "12h", label = "12 hours")]
   HalfDay,
   #[choice(value = "24h", label = "24 hours")]
   Day,
   #[choice(value = "72h", label = "72 hours")]
   ThreeDays,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "host",
      title = "File host",
      description = "Where /bigupload sends files. Anyone with the link can download them",
      default = FileHost::Catbox
   )]
   host:      FileHost,
   #[setting(
      key = "litterboxTime",
      title = "Litterbox keeps files for",
      description = "How long Litterbox keeps a file before deleting it",
      default = Keep::ThreeDays
   )]
   keep:      Keep,
   #[setting(
      key = "askFirst",
      title = "Ask before uploading",
      description = "Show a yes or no box naming the file and the host first",
      default = true
   )]
   ask_first: bool,
   #[setting(
      key = "putInBox",
      title = "Put the link in the message box",
      description = "Off, the link is copied instead",
      default = true
   )]
   put_in_box: bool,
   #[setting(
      key = "autoSend",
      title = "Send the link right away",
      description = "Sends the link as a message in the chat you ran /bigupload in, instead of the message box",
      default = false
   )]
   auto_send:  bool,
   #[setting(
      key = "showDestinationPreview",
      title = "Show where the file goes",
      description = "Names the upload site and its address when asking, or as uploading starts",
      default = true
   )]
   show_where: bool,
   #[setting(
      key = "wrapVideoEmbeds",
      title = "Wrap video links so they play in chat",
      description = "Puts embeds.video in front of a video's link, a third-party site that plays it",
      default = false
   )]
   wrap_video: bool,
}

thread_local! {
   static COMMAND: RefCell<Option<Command>> = const { RefCell::new(None) };
   static BUSY: RefCell<bool> = const { RefCell::new(false) };
}

fn log(text: &str) {
   write(Level::Warn, &format!("big-upload: {text}"));
}

fn host(options: &Options) -> Host {
   match options.host {
      FileHost::Catbox => Host::Catbox,
      FileHost::Litterbox => Host::Litterbox(match options.keep {
         Keep::Hour => "1h",
         Keep::HalfDay => "12h",
         Keep::Day => "24h",
         Keep::ThreeDays => "72h",
      }),
   }
}

fn declare() -> Result<(), String> {
   let options = vec![CommandOption {
      name: "file".to_owned(),
      description: "The file to upload (Sunbird reads files up to 25 MB)".to_owned(),
      kind: OptionKind::Attachment,
      required: true,
      ..Default::default()
   }];
   let command = declare_command(
      0,
      "bigupload",
      "Upload a file too big for Discord to Catbox or Litterbox, and get its link",
      None,
      &CommandShape::Options(options),
   )
   .map_err(|err| format!("/bigupload: {err:?}"))?;
   COMMAND.set(Some(command));
   Ok(())
}

async fn confirm(text: String) -> bool {
   let options = vec![
      Choice {
         label: "Upload".to_owned(),
         icon: None,
         danger: false,
      },
      Choice {
         label: "Cancel".to_owned(),
         icon: None,
         danger: false,
      },
   ];
   choose(Some("Big file upload".to_owned()), Some(text), options).await == Some(0)
}

async fn upload(invocation: Invocation, place: Place) -> Result<String, String> {
   let options = Options::load();
   let host = host(&options);
   let file = invocation
      .arguments
      .into_iter()
      .find_map(|argument| match argument.value {
         OptionValue::Attachment(file) => Some(file),
         _ => None,
      })
      .ok_or("no file was picked")?;
   if file.bytes.len() as u64 > host.limit() {
      return Err(format!("{} takes files up to {}", host.name(), logic::size(host.limit())));
   }
   if options.ask_first {
      let question = logic::question(host, &file.filename, file.bytes.len() as u64, options.show_where);
      if !confirm(question).await {
         return Ok("Nothing was uploaded.".to_owned());
      }
   }
   toast(&logic::starting(host, &file.filename, options.show_where));
   let (boundary, body) = logic::form(host, &file.filename, &file.content_type, &file.bytes, now());
   let request = Request {
      method:  Method::Post,
      url:     host.url().to_owned(),
      headers: vec![("Content-Type".to_owned(), format!("multipart/form-data; boundary={boundary}"))],
      body:    Some(body),
   };
   let response = fetch(request).await.map_err(|err| match err {
      sunbird::plugin::http::FetchError::Timeout => format!("{} took too long (Sunbird waits 15 s)", host.name()),
      other => format!("the upload failed ({other:?})"),
   })?;
   let link = logic::link(host, response.status, &response.body)?;
   let link = logic::shared_link(&link, &file.filename, options.wrap_video);
   if options.auto_send
      && let Some(channel) = place.channel
   {
      let write = Write {
         method: WriteMethod::Post,
         path:   format!("/channels/{channel}/messages"),
         body:   Some(logic::message_body(&link)),
      };
      match send(write).await {
         Ok(response) if response.status < 300 => {
            return Ok(format!("{} is on {}; its link is sent.", file.filename, host.name()));
         },
         Ok(response) => log(&format!("Discord refused the link message ({})", response.status)),
         Err(err) => log(&format!("the link message failed ({err:?})")),
      }
   }
   // Only into the chat it was asked from: a link typed into another chat could end up sent there.
   let same_chat = place.channel.is_some() && current_place().channel == place.channel;
   if options.put_in_box && same_chat && insert_composer(&format!("{link} ")).is_ok() {
      Ok(format!("{} is on {}; its link is in your message box.", file.filename, host.name()))
   } else {
      copy(&link);
      Ok(format!("{} is on {}; its link is copied.", file.filename, host.name()))
   }
}

struct BigUpload;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [http, discord_write],
   enabled: false,
   warning: "/bigupload sends the file you pick to Catbox or Litterbox, where anyone with the link can download it",
   description: "Big file upload: /bigupload puts a file too big for Discord on Catbox or Litterbox and gives you its link",
   version: "0.2.0",
   author: "Halo",
)]
impl Plugin for BigUpload {
   async fn init() -> Result<(), String> {
      declare()
   }

   async fn invoked(_tag: u32, invocation: Invocation, place: Place) -> Outcome {
      if BUSY.replace(true) {
         return Outcome::Reply("Still uploading the last file; try again when it's done.".to_owned());
      }
      let result = upload(invocation, place).await;
      BUSY.set(false);
      match result {
         Ok(done) => {
            toast(&done);
            Outcome::None
         },
         // A toast, since Sunbird stops waiting for a command's answer after 10 s.
         Err(reason) => {
            log(&reason);
            toast(&format!("Couldn't upload the file: {reason}"));
            Outcome::None
         },
      }
   }
}
