//! StreamEnhancer: Halo's own picture as his Go Live preview, the still people see before they
//! watch. Phoenix uploads a still of the stream with `POST /streams/{key}/preview`; this replaces
//! the picture in that request with the one in "Preview picture". A wasm plugin can't read files,
//! so the native library in `native/` reads and converts it. When the picture can't be read, the
//! stream's own still goes as Phoenix made it.
//!
//! "Raise Go Live's bit rate cap" (off) has the same library hook the media engine's video bit
//! rate limits and lift the most a stream may take to Halo's cap.

mod logic;

use std::cell::Cell;

use exports::sunbird::plugin::discord_write_handler::RequestVerdict;
use sunbird::plugin::{
   discord::{
      Endpoint,
      Interceptor,
      Method,
      Pattern,
      Request,
      Route,
   },
   discord_write::intercept_requests,
   entities::Body,
   json::{
      Kind,
      Value,
   },
   log::{
      Level,
      write,
   },
   native::{
      call,
      load,
   },
};

/// The library's SHA-256, written by `build-native.sh` next to this file.
const SHA256: &str = include_str!("../native.sha256");
/// Never fetched: Sunbird uses the copy saved as `native/<sha256>.so` in its home when its hash
/// matches. Without one it would fetch this URL, which curl rejects as malformed (a bracketed
/// host that is no IPv6 address) before any lookup, proxy or connection.
const URL: &str = "https://[hc-halo-stream]/libhc_halo_stream_native.so";

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum Cap {
   #[choice(value = "15000", label = "15 Mbit/s")]
   Fifteen,
   #[choice(value = "20000", label = "20 Mbit/s")]
   Twenty,
   #[choice(value = "25000", label = "25 Mbit/s")]
   TwentyFive,
   #[choice(value = "30000", label = "30 Mbit/s")]
   Thirty,
   #[choice(value = "40000", label = "40 Mbit/s")]
   Forty,
   #[choice(value = "50000", label = "50 Mbit/s")]
   Fifty,
}

impl Cap {
   const fn kbps(self) -> u32 {
      match self {
         Self::Fifteen => 15_000,
         Self::Twenty => 20_000,
         Self::TwentyFive => 25_000,
         Self::Thirty => 30_000,
         Self::Forty => 40_000,
         Self::Fifty => 50_000,
      }
   }
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "raiseCap",
      title = "Raise Go Live's bit rate cap",
      description = "Lets a stream's video climb past Discord's own 9 Mbit/s (10 at most) to the \
                     cap below, while your connection keeps up. Hooks Phoenix's media engine. \
                     Takes effect on the next stream",
      default = false
   )]
   raise_cap:      bool,
   #[setting(
      key = "streamCap",
      title = "Most video bit rate",
      description = "The most a stream's video may take while the cap is raised",
      default = Cap::Fifty
   )]
   stream_cap:     Cap,
   #[setting(
      key = "customPreview",
      title = "Custom stream preview",
      description = "Shows the picture below as your stream's preview, the still people see \
                     before they watch, in place of a still of your screen",
      default = false
   )]
   custom_preview: bool,
   #[setting(
      key = "previewPath",
      title = "Preview picture",
      description = "A picture file, made a JPEG at most 1280 by 720. ~ is your home folder. If \
                     it can't be read, your screen's still goes",
      default = ""
   )]
   preview_path:   String,
}

thread_local! {
   static LIBRARY: Cell<Option<u32>> = const { Cell::new(None) };
   /// Whether a load is under way. Only one runs (a second `load` would retire the first's id),
   /// and the one that lands applies the settings as they are then.
   static LOADING: Cell<bool> = const { Cell::new(false) };
   static HOOK: std::cell::RefCell<Option<Interceptor>> = const { std::cell::RefCell::new(None) };
}

/// The library's id, loading it if no load is under way; None while another call's load runs
/// (that one finishes the work) or when it can't be loaded.
async fn library() -> Option<u32> {
   if let Some(id) = LIBRARY.get() {
      return Some(id);
   }
   if LOADING.get() {
      return None;
   }
   LOADING.set(true);
   let loaded = load(URL.to_owned(), SHA256.trim().to_owned()).await;
   LOADING.set(false);
   match loaded {
      Ok(id) => {
         LIBRARY.set(Some(id));
         Some(id)
      },
      Err(err) => {
         write(
            Level::Warn,
            &format!("stream: native library not loaded ({err}); your screen's still goes"),
         );
         None
      },
   }
}

/// Sets the engine's cap: Halo's while raised, Discord's own otherwise (which never hooks).
fn set_cap(id: u32, options: &Options) {
   let kbps = if options.raise_cap { options.stream_cap.kbps() } else { 0 };
   match call(id, "hc_stream_engine", format!("cap={kbps}").as_bytes()) {
      Ok(Some(answer)) => {
         let answer = String::from_utf8_lossy(&answer);
         let level = if answer.contains("\"hooked\":true") || kbps == 0 {
            Level::Info
         } else {
            Level::Warn
         };
         write(level, &format!("stream: bit rate cap {kbps} kbit/s: {answer}"));
      },
      Ok(None) => write(Level::Warn, "stream: bit rate cap: no answer"),
      Err(err) => write(Level::Warn, &format!("stream: bit rate cap: {err}")),
   }
}

/// Loads the library when the preview or the cap needs it, then applies the settings as they are
/// after the wait, and logs whether each works.
async fn apply() {
   let wanted = {
      let options = Options::load();
      options.raise_cap || options.custom_preview
   };
   if !wanted && LIBRARY.get().is_none() {
      return;
   }
   let Some(id) = library().await else {
      return;
   };
   // Nothing below waits, so these are the newest settings and no other change runs in between.
   let options = Options::load();
   set_cap(id, &options);
   if !options.custom_preview {
      return;
   }
   match call(id, "hc_stream_preview_check", options.preview_path.trim().as_bytes()) {
      Ok(Some(answer)) => {
         let answer = String::from_utf8_lossy(&answer);
         if let Some(ok) = answer.strip_prefix("ok: ") {
            write(Level::Info, &format!("stream: preview picture ready ({ok})"));
         } else {
            write(Level::Warn, &format!("stream: preview picture: {answer}; your screen's still goes"));
         }
      },
      Ok(None) => write(Level::Warn, "stream: preview picture: no answer"),
      Err(err) => write(Level::Warn, &format!("stream: preview picture: {err}")),
   }
}

/// Halo's picture as the upload's `data:` URI, read now so a changed file is picked up.
fn picture(id: u32, path: &str) -> Result<String, String> {
   match call(id, "hc_stream_preview", path.trim().as_bytes()) {
      Ok(Some(answer)) => logic::preview_answer(&answer),
      Ok(None) => Err("no answer".to_owned()),
      Err(err) => Err(err),
   }
}

/// The keys of `json`, for a log line about a body of an unexpected shape (no values).
fn keys(json: &Value) -> String {
   json
      .entries()
      .into_iter()
      .map(|(key, _)| key)
      .collect::<Vec<_>>()
      .join(", ")
}

fn rewrite(request: &Request, body: &Body) -> Result<String, String> {
   let key = logic::preview_upload_key(&request.path).ok_or("not a preview upload")?;
   let options = Options::load();
   if !options.custom_preview {
      return Err(String::new());
   }
   let id = LIBRARY.get().ok_or("the native library is not loaded")?;
   let json = body
      .text()
      .as_deref()
      .and_then(Value::parse)
      .ok_or("the upload is not JSON")?;
   let thumbnail = json.get("thumbnail").filter(|value| value.kind() == Kind::Text);
   if !thumbnail
      .and_then(|value| value.text())
      .is_some_and(|text| logic::is_picture_uri(&text))
   {
      return Err(format!("the upload has no picture where expected (keys: {})", keys(&json)));
   }
   let uri = picture(id, &options.preview_path)?;
   let quoted = logic::thumbnail_json(&uri).ok_or("the picture is not a JPEG URI")?;
   if !json.set("thumbnail", &quoted) {
      return Err("the upload could not be changed".to_owned());
   }
   let kind = match logic::stream_kind(&key) {
      logic::StreamKind::Server => "server",
      logic::StreamKind::Call => "call",
      logic::StreamKind::Other => "other",
   };
   write(
      Level::Info,
      &format!("stream: sent your preview picture ({} KB, {kind} stream)", uri.len() / 1024),
   );
   Ok(json.to_text())
}

struct StreamEnhancer;

#[sunbird_sdk::plugin(
   name: "StreamEnhancer",
   platform: "linux",
   settings: Options,
   grants: [discord_write, native],
   enabled: false,
   warning: "Runs its own native library to read your preview picture and, if you raise the \
             cap, hook Phoenix's media engine (Sunbird asks first)",
   description: "Your own picture as your Go Live preview, and a higher Go Live bit rate cap",
   version: "0.1.0",
   author: "Halo",
)]
impl Plugin for StreamEnhancer {
   async fn init() -> Result<(), String> {
      let hook = intercept_requests(0, &Route {
         method:   Some(Method::Post),
         endpoint: Endpoint::Path(Pattern {
            prefix: "/streams/".to_owned(),
            suffix: Some("/preview".to_owned()),
         }),
      });
      HOOK.set(Some(hook));
      apply().await;
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _settings: Options) {
      apply().await;
   }

   fn discord_request(_tag: u32, request: Request, body: &Body) -> RequestVerdict {
      if request.method != Method::Post || !logic::is_preview_upload("POST", &request.path) {
         return RequestVerdict::Keep;
      }
      match rewrite(&request, body) {
         Ok(text) => RequestVerdict::Replace(text),
         Err(why) => {
            if !why.is_empty() {
               write(Level::Warn, &format!("stream: your screen's still goes: {why}"));
            }
            RequestVerdict::Keep
         },
      }
   }
}
