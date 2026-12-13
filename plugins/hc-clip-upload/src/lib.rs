mod logic;

use std::cell::RefCell;

use logic::Clip;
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
   host::{
      current_user,
      now,
   },
   http::{
      Method,
      Request,
      fetch,
   },
   json::Value,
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
      description = "Show a yes or no box with the clip's name, size and title before it is sent",
      default = true
   )]
   ask_first: bool,
   #[setting(
      key = "addMe",
      title = "Put me in the clip",
      description = "List you as one of the people in the clip, as Discord's own clips do",
      default = true
   )]
   add_me:    bool,
}

thread_local! {
   static COMMAND: RefCell<Option<Command>> = const { RefCell::new(None) };
   static BUSY: RefCell<bool> = const { RefCell::new(false) };
}

fn log(text: &str) {
   write(Level::Warn, &format!("clip-upload: {text}"));
}

fn option(name: &str, description: &str, kind: OptionKind, required: bool) -> CommandOption {
   CommandOption {
      name: name.to_owned(),
      description: description.to_owned(),
      kind,
      required,
      ..Default::default()
   }
}

fn declare() -> Result<(), String> {
   let options = vec![
      option("clip", "The video to send, an MP4", OptionKind::Attachment, true),
      option("title", "The clip's title. Left out: the file's name", OptionKind::Text, false),
      option("text", "A message to send with the clip", OptionKind::Text, false),
      option("with", "Someone else in the clip", OptionKind::User, false),
      option("spoiler", "Hide the clip behind a spoiler", OptionKind::Boolean, false),
   ];
   let command = declare_command(
      0,
      "clipupload",
      "Send a video file here as a Discord clip",
      None,
      &CommandShape::Options(options),
   )
   .map_err(|err| format!("/clipupload: {err:?}"))?;
   COMMAND.set(Some(command));
   Ok(())
}

async fn confirm(clip: &Clip) -> bool {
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
   choose(Some("Clip Upload".to_owned()), Some(logic::question(clip)), options).await == Some(0)
}

async fn discard(uploaded_filename: &str) {
   let request = Write {
      method: WriteMethod::Delete,
      path:   logic::discard_path(uploaded_filename),
      body:   None,
   };
   match send(request).await {
      Ok(response) if (200..300).contains(&response.status) || response.status == 404 => {},
      // Discord drops uploads no message took on its own after a while.
      Ok(response) => {
         log(&format!("Discord kept an unused upload ({}); it expires by itself", response.status));
      },
      Err(err) => log(&format!("couldn't throw away an unused upload: {}", err.name())),
   }
}

/// Uploads the clip's bytes to `channel` as a send would; the name Discord stored it under.
async fn upload(channel: u64, clip: &Clip, bytes: Vec<u8>) -> Result<String, String> {
   let request = Write {
      method: WriteMethod::Post,
      path:   format!("/channels/{channel}/attachments"),
      body:   Some(logic::upload_request(clip)),
   };
   let response = send(request).await.map_err(|err| err.name().to_owned())?;
   if logic::too_big(response.status, &response.body) {
      return Err(format!(
         "{} is too big for your Discord upload limit. Big File Upload can put it on a file host \
          (as a link, not a clip)",
         logic::size(clip.size)
      ));
   }
   if !(200..300).contains(&response.status) {
      return Err(format!("Discord refused the upload ({})", response.status));
   }
   let answer = Value::parse(&response.body).ok_or("Discord's upload answer wasn't JSON")?;
   let target = answer
      .get("attachments")
      .map(|list| list.items())
      .unwrap_or_default()
      .into_iter()
      .next()
      .ok_or("Discord's upload answer had no file")?;
   let (Some(url), Some(stored)) = (
      target.get("upload_url").and_then(|url| url.text()),
      target.get("upload_filename").and_then(|name| name.text()),
   ) else {
      return Err("Discord's upload answer had no address".to_owned());
   };
   // The upload address is signed, so it takes no login.
   let put = Request {
      method:  Method::Put,
      url,
      headers: Vec::new(),
      body:    Some(bytes),
   };
   match fetch(put).await {
      Ok(response) if (200..300).contains(&response.status) => Ok(stored),
      Ok(response) => {
         discard(&stored).await;
         Err(format!("the file server refused the clip ({})", response.status))
      },
      Err(err) => {
         discard(&stored).await;
         Err(format!("the clip didn't upload ({err:?})"))
      },
   }
}

async fn run(invocation: Invocation, place: Place) -> Result<String, String> {
   let channel = place.channel.ok_or("open the chat to send it to first")?;
   let account = current_user();
   let options = Options::load();
   let mut file = None;
   let mut title = String::new();
   let mut text = String::new();
   let mut with = None;
   let mut spoiler = false;
   for argument in invocation.arguments {
      match argument.value {
         OptionValue::Attachment(picked) => file = Some(picked),
         OptionValue::Text(value) if argument.name == "title" => title = value,
         OptionValue::Text(value) if argument.name == "text" => text = value,
         OptionValue::User(id) => with = Some(id),
         OptionValue::Boolean(value) => spoiler = value,
         _ => {},
      }
   }
   let file = file.ok_or("no video was picked")?;
   if !logic::is_clip_file(&file.filename, &file.content_type) {
      return Err(
         "Discord only takes MP4 clips (H.264 video, AAC sound). Turn the video into an MP4 first"
            .to_owned(),
      );
   }
   let mut participants = Vec::new();
   if options.add_me {
      participants.extend(account);
   }
   participants.extend(with.filter(|id| Some(*id) != account));
   let filename = file.filename.rsplit(['/', '\\']).next().unwrap_or("clip.mp4").to_owned();
   let clip = Clip {
      title: logic::title(&title, &filename),
      filename,
      size: file.bytes.len(),
      spoiler,
      created_at: logic::iso_time(now()),
      participants,
   };
   let still_here = || current_place().channel == Some(channel) && current_user() == account;
   if options.ask_first {
      if !confirm(&clip).await {
         return Ok("Nothing was sent.".to_owned());
      }
      if !still_here() {
         return Ok("You left the chat, so nothing was sent.".to_owned());
      }
   }
   toast("Uploading the clip...");
   let stored = upload(channel, &clip, file.bytes).await?;
   if !still_here() {
      discard(&stored).await;
      return Ok("You left the chat while the clip uploaded, so nothing was sent.".to_owned());
   }
   let message = Write {
      method: WriteMethod::Post,
      path:   format!("/channels/{channel}/messages"),
      body:   Some(logic::message_body(&text, &clip, &stored, now() << 22)),
   };
   match send(message).await {
      Ok(response) if (200..300).contains(&response.status) => Ok("Sent the clip.".to_owned()),
      Ok(response) => {
         discard(&stored).await;
         Err(format!("Discord refused the message ({})", response.status))
      },
      Err(err) => {
         discard(&stored).await;
         Err(err.name().to_owned())
      },
   }
}

struct ClipUpload;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write, http],
   enabled: false,
   warning: "/clipupload sends the video to the open chat as you, after asking",
   description: "Clip Upload: /clipupload sends a video file here as a Discord clip",
   version: "0.1.0",
   author: "Halo (from Equicord's ClipUpload)",
)]
impl Plugin for ClipUpload {
   async fn init() -> Result<(), String> {
      declare()
   }

   async fn invoked(_tag: u32, invocation: Invocation, place: Place) -> Outcome {
      if BUSY.replace(true) {
         return Outcome::Reply("Still sending the last clip; try again in a moment.".to_owned());
      }
      let result = run(invocation, place).await;
      BUSY.set(false);
      // A toast, since Sunbird stops waiting for a command's answer after 10 s.
      match result {
         Ok(done) => toast(&done),
         Err(reason) => {
            log(&reason);
            toast(&format!("No clip: {reason}"));
         },
      }
      Outcome::None
   }
}
