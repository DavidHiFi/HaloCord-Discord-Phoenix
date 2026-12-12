mod logic;

use std::{
   cell::RefCell,
   collections::{
      HashMap,
      HashSet,
      VecDeque,
   },
};

use sunbird::plugin::{
   entities::{
      Attachment,
      Message,
   },
   host::now,
   http::{
      Method,
      Request,
      Response,
      fetch,
   },
   json::Value,
   ui::{
      Action,
      Choice,
      Decorator,
      MessageAction,
      Piece,
      Rendered,
      add_message_action,
      copy,
      decorate,
      toast,
   },
};
use sunbird_sdk::Decoration;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "serverUrl",
      title = "Speech server",
      description = "Where audio goes to be turned into text. The default is a whisper.cpp server on this computer",
      default = "http://127.0.0.1:8080/inference"
   )]
   server:     String,
   #[setting(
      key = "localOnly",
      title = "Only this computer",
      description = "Refuse a speech server that is not on this computer, so voice messages never leave it",
      default = true
   )]
   local_only: bool,
   #[setting(key = "fileField", title = "Audio field name", description = "The form field the server reads the audio from", default = "file")]
   field:      String,
   #[setting(
      key = "model",
      title = "Model name",
      description = "Sent as the model field, which OpenAI style servers need. Leave empty for whisper.cpp",
      default = ""
   )]
   model:      String,
   #[setting(key = "language", title = "Language", description = "Spoken language code, like en or de, or auto to let the server guess", default = "auto")]
   language:   String,
   #[setting(key = "responseFormat", title = "Reply format", description = "Sent as response_format. json suits whisper.cpp and OpenAI style servers", default = "json")]
   format:     String,
   #[setting(key = "maxMegabytes", title = "Largest file", description = "Skip audio bigger than this many megabytes, from 1 to 60", default = 25.0)]
   max_mb:     f64,
   #[setting(key = "underMessage", title = "Show under the message", description = "Put the text under the voice message. Off shows it in a toast instead", default = true)]
   under:      bool,
   #[setting(key = "copyText", title = "Copy the text", description = "Copy each transcript as soon as it arrives", default = false)]
   copy_text:  bool,
   #[setting(key = "kept", title = "Transcripts kept", description = "How many transcripts stay under messages, from 10 to 1000", default = 200.0)]
   kept:       f64,
}

const TRANSCRIBE: u32 = 1;
const COPY: u32 = 2;
const HIDE: u32 = 3;
const LINE: u32 = 4;

#[derive(Default)]
struct State {
   lines:    HashMap<u64, String>,
   order:    VecDeque<u64>,
   busy:     HashSet<u64>,
   under:    bool,
   line:     Option<Decorator>,
   _actions: Vec<Action>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn kept(options: &Options) -> usize {
   if options.kept.is_finite() { options.kept.clamp(10.0, 1000.0) as usize } else { 200 }
}

fn trim_to(most: usize) {
   STATE.with_borrow_mut(|state| {
      while state.order.len() > most {
         if let Some(old) = state.order.pop_front() {
            state.lines.remove(&old);
         }
      }
   });
}

fn invalidate(id: Option<u64>) {
   STATE.with_borrow(|state| {
      if let Some(line) = &state.line {
         line.invalidate(id);
      }
   });
}

/// The message's audio files that sit on Discord's own servers.
fn audio(message: &Message) -> Vec<Attachment> {
   message
      .attachments()
      .into_iter()
      .filter(|file| {
         logic::is_audio(file.content_type().as_deref(), file.filename().as_deref())
            && file.url().is_some_and(|url| logic::is_discord_file(&url))
      })
      .collect()
}

fn status_error(what: &str, response: &Response) -> String {
   let body = String::from_utf8_lossy(&response.body);
   let said = Value::parse(&body)
      .and_then(|json| {
         json.get("error").and_then(|error| error.text().or_else(|| error.get("message")?.text()))
      })
      .unwrap_or_default();
   if said.is_empty() { format!("{what} said {}", response.status) } else { format!("{what} said {}: {said}", response.status) }
}

/// The text in a speech server's reply: `text`, joined `segments`, or the plain body.
fn heard(body: &[u8]) -> String {
   let raw = String::from_utf8_lossy(body);
   let Some(json) = Value::parse(&raw) else {
      return logic::tidy(&raw);
   };
   if let Some(text) = json.get("text").and_then(|text| text.text()) {
      return logic::tidy(&text);
   }
   let joined: Vec<String> = json
      .get("segments")
      .map(|segments| segments.items().into_iter().filter_map(|segment| segment.get("text")?.text()).collect())
      .unwrap_or_default();
   logic::tidy(&joined.join(" "))
}

async fn transcribe(file: &Attachment, options: &Options) -> Result<String, String> {
   let url = file.url().ok_or("the file has no address")?;
   let server = options.server.trim().to_owned();
   if !logic::is_server_url(&server) {
      return Err("the speech server address is not a web address. Set it in the plugin's settings".to_owned());
   }
   if options.local_only && !logic::is_local_server(&server) {
      return Err("the speech server is not on this computer. Turn off Only this computer to use it".to_owned());
   }
   let get = Request { method: Method::Get, url, headers: Vec::new(), body: None };
   let audio = fetch(get).await.map_err(|err| format!("could not download the audio ({err:?})"))?;
   if !(200..300).contains(&audio.status) {
      return Err(status_error("Discord", &audio));
   }
   if audio.body.len() > logic::byte_limit(options.max_mb) {
      return Err("the audio is bigger than the Largest file setting".to_owned());
   }
   let edge = logic::boundary(now() ^ audio.body.len() as u64);
   let name = file.filename().unwrap_or_else(|| "voice-message.ogg".to_owned());
   let kind = file.content_type().filter(|kind| !kind.trim().is_empty()).unwrap_or_else(|| "audio/ogg".to_owned());
   let field = if options.field.trim().is_empty() { "file" } else { options.field.trim() };
   let body = logic::multipart(&edge, field, &name, &kind, &audio.body, &[
      ("response_format", options.format.as_str()),
      ("language", logic::language(&options.language)),
      ("model", options.model.as_str()),
   ]);
   let post = Request {
      method:  Method::Post,
      url:     server,
      headers: vec![("Content-Type".to_owned(), logic::form_type(&edge))],
      body:    Some(body),
   };
   let reply = fetch(post).await.map_err(|err| format!("could not reach the speech server ({err:?})"))?;
   if !(200..300).contains(&reply.status) {
      return Err(status_error("The speech server", &reply));
   }
   Ok(heard(&reply.body))
}

fn row(label: &str, priority: i32) -> MessageAction {
   MessageAction {
      row: Choice { label: label.to_owned(), icon: None, danger: false },
      priority,
      conditional: true,
      children: Vec::new(),
   }
}

struct VoiceMessageTranscriber;

#[sunbird_sdk::plugin(
   settings: Options,
   grants: [http],
   enabled: false,
   warning: "Downloads voice messages you pick and sends them to the speech server set in its settings. By default that must be a server on this computer",
   description: "Turns voice messages into text with a Whisper speech server you run",
   version: "0.1.0",
   author: "HaloCord (from Equicord's VoiceMessageTranscriber)",
)]
impl Plugin for VoiceMessageTranscriber {
   async fn init() -> Result<(), String> {
      let mut actions = Vec::new();
      for (tag, label, priority) in [(TRANSCRIBE, "Transcribe voice message", 0), (COPY, "Copy transcript", -1), (HIDE, "Hide transcript", -2)] {
         actions.push(add_message_action(tag, &row(label, priority)).map_err(|err| err.name().to_owned())?);
      }
      let line = decorate(LINE, Decoration::MessageContent.name(), 0).map_err(|err| err.name().to_owned())?;
      let under = Options::load().under;
      STATE.with_borrow_mut(|state| {
         state.under = under;
         state._actions = actions;
         state.line = Some(line);
      });
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      match key {
         OptionsKey::Kept => {
            trim_to(kept(&options));
            invalidate(None);
         },
         OptionsKey::Under => {
            STATE.with_borrow_mut(|state| state.under = options.under);
            invalidate(None);
         },
         _ => {},
      }
   }

   fn action_visible(tag: u32, message: &Message) -> bool {
      let Some(id) = message.id() else {
         return false;
      };
      match tag {
         TRANSCRIBE => !audio(message).is_empty() && !STATE.with_borrow(|state| state.busy.contains(&id)),
         COPY | HIDE => STATE.with_borrow(|state| state.lines.contains_key(&id)),
         _ => false,
      }
   }

   async fn message_action(tag: u32, _child: Option<u32>, message: &Message) {
      let Some(id) = message.id() else {
         return;
      };
      match tag {
         COPY => {
            if let Some(text) = STATE.with_borrow(|state| state.lines.get(&id).cloned()) {
               copy(text.strip_prefix("Transcript: ").unwrap_or(&text));
               toast("Transcript copied");
            }
            return;
         },
         HIDE => {
            STATE.with_borrow_mut(|state| {
               state.lines.remove(&id);
               state.order.retain(|kept| *kept != id);
            });
            invalidate(Some(id));
            return;
         },
         _ => {},
      }
      let files = audio(message);
      if files.is_empty() || !STATE.with_borrow_mut(|state| state.busy.insert(id)) {
         return;
      }
      toast("Transcribing...");
      let options = Options::load();
      let mut parts = Vec::new();
      let mut failed = None;
      for file in &files {
         match transcribe(file, &options).await {
            Ok(text) if !text.is_empty() => parts.push(text),
            Ok(_) => {},
            Err(err) => {
               failed = Some(err);
               break;
            },
         }
      }
      STATE.with_borrow_mut(|state| state.busy.remove(&id));
      if let Some(err) = failed {
         toast(&format!("Could not transcribe: {err}"));
         return;
      }
      let text = parts.join(" / ");
      if options.copy_text && !text.is_empty() {
         copy(&text);
      }
      let shown = logic::line(&text);
      if !options.under {
         toast(&shown);
      }
      STATE.with_borrow_mut(|state| {
         state.order.retain(|old| *old != id);
         state.order.push_back(id);
         state.lines.insert(id, shown);
      });
      trim_to(kept(&options));
      invalidate(Some(id));
   }

   fn render(_tag: u32, id: u64) -> Option<Rendered> {
      let text = STATE.with_borrow(|state| if state.under { state.lines.get(&id).cloned() } else { None })?;
      Some(Rendered { pieces: vec![Piece { text, color: None, icons: Vec::new() }], tint: None })
   }
}
