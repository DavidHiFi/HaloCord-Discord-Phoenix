mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use hcs_logic::{
   json,
   local::iso_time,
};
use logic::Gif;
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
   discord::get,
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   host::now,
   json::Value,
   types::Place,
   ui::save_file,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "skipDuplicates",
      title = "Skip GIFs you already have",
      description = "An import leaves out GIFs that are already in your favourites",
      default = true
   )]
   skip_duplicates: bool,
   #[setting(
      key = "readable",
      title = "Readable export file",
      description = "Spread the exported file over many lines so it is easy to read",
      default = true
   )]
   readable:        bool,
   #[setting(
      key = "maxImport",
      title = "Most GIFs per import",
      description = "An import adds at most this many GIFs, oldest first",
      default = 500.0
   )]
   max_import:      f64,
}

impl Options {
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped"
   )]
   fn max_import(&self) -> usize {
      if self.max_import.is_finite() { self.max_import.clamp(1.0, 5_000.0) as usize } else { 500 }
   }
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Export,
   Import,
}

const SETTINGS: &str = "/users/@me/settings-proto/2";
const UNEXPECTED: &str = "Discord sent an unexpected answer";

thread_local! {
   static COMMANDS: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
   static BUSY: Cell<bool> = const { Cell::new(false) };
}

async fn saved() -> Result<Vec<Gif>, String> {
   let response = get(SETTINGS.to_owned()).await.map_err(|err| format!("Could not reach Discord ({})", err.name()))?;
   if response.status != 200 {
      return Err(format!("Discord did not send your GIF list (HTTP {})", response.status));
   }
   let encoded = Value::parse(&response.body).and_then(|body| body.get("settings")?.text()).ok_or(UNEXPECTED)?;
   let bytes = logic::from_base64(&encoded).ok_or(UNEXPECTED)?;
   Ok(logic::decode(&bytes).ok_or(UNEXPECTED)?)
}

fn file_text(gifs: &[Gif], readable: bool) -> String {
   let items = gifs.iter().map(|gif| {
      json::object([
         ("url", json::string(&gif.url)),
         ("src", json::string(&gif.src)),
         ("width", gif.width.to_string()),
         ("height", gif.height.to_string()),
         ("format", gif.format.to_string()),
         ("order", gif.order.to_string()),
      ])
   });
   let separator = if readable { ",\n    " } else { "," };
   let list: Vec<String> = items.collect();
   let gifs_text = if readable && !list.is_empty() {
      format!("[\n    {}\n  ]", list.join(separator))
   } else {
      format!("[{}]", list.join(separator))
   };
   let fields = [
      ("version", "2".to_owned()),
      ("exportedAt", json::string(&iso_time(now()))),
      ("totalGifs", gifs.len().to_string()),
      ("gifs", gifs_text),
   ];
   if readable {
      let lines: Vec<String> = fields.iter().map(|(key, value)| format!("  {}: {value}", json::string(key))).collect();
      format!("{{\n{}\n}}\n", lines.join(",\n"))
   } else {
      json::object(fields)
   }
}

fn number(value: &Value, key: &str) -> u32 {
   value.get(key).and_then(|field| field.unsigned()).map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
}

fn format_of(value: &Value) -> u32 {
   match value.get("format").and_then(|field| field.text()).as_deref() {
      Some("image" | "IMAGE" | "gif") => return 1,
      Some("video" | "VIDEO" | "mp4") => return 2,
      _ => {},
   }
   number(value, "format")
}

/// The GIFs in an export from this plugin or TestCord's GifTransfer (an object with `gifs`, or
/// a bare list of GIF objects or links).
fn read_file(bytes: &[u8]) -> Option<Vec<Gif>> {
   let text = std::str::from_utf8(bytes).ok()?;
   let root = Value::parse(text.trim_start_matches('\u{feff}'))?;
   let list = root.get("gifs").map_or_else(|| root.items(), |gifs| gifs.items());
   let mut out = Vec::new();
   for (index, item) in list.iter().enumerate() {
      let order = u32::try_from(index + 1).unwrap_or(u32::MAX);
      if let Some(url) = item.text() {
         out.push(Gif {
            src: url.clone(),
            url,
            order,
            ..Gif::default()
         });
         continue;
      }
      let Some(url) = item.get("url").and_then(|url| url.text()) else {
         continue;
      };
      let src = item.get("src").and_then(|src| src.text()).unwrap_or_else(|| url.clone());
      let saved_order = number(item, "order");
      out.push(Gif {
         url,
         src,
         width: number(item, "width"),
         height: number(item, "height"),
         format: format_of(item),
         order: if saved_order == 0 { order } else { saved_order },
      });
   }
   Some(out)
}

async fn export() -> String {
   let gifs = match saved().await {
      Ok(gifs) => gifs,
      Err(note) => return format!("Export failed. {note}."),
   };
   if gifs.is_empty() {
      return "You have no favourite GIFs to export.".to_owned();
   }
   let text = file_text(&gifs, Options::load().readable);
   match save_file(logic::file_name(&iso_time(now())[..19]), text.into_bytes()).await {
      Ok(true) => format!("Saved {} favourite GIFs.", gifs.len()),
      Ok(false) => "Export cancelled.".to_owned(),
      Err(err) => format!("Export failed. Could not save the file ({}).", err.name()),
   }
}

async fn import(bytes: &[u8]) -> String {
   let Some(file) = read_file(bytes) else {
      return "That file is not a GIF export. Pick a .json file from /gifexport or TestCord's GifTransfer."
         .to_owned();
   };
   if file.is_empty() {
      return "That file has no GIFs in it.".to_owned();
   }
   let options = Options::load();
   let have = match saved().await {
      Ok(gifs) => gifs,
      Err(note) => return format!("Import failed. {note}."),
   };
   let mut added = logic::additions(&have, &file, options.skip_duplicates);
   let left_out = added.len().saturating_sub(options.max_import());
   added.truncate(options.max_import());
   if added.is_empty() {
      return format!("All {} GIFs in that file are already in your favourites.", file.len());
   }
   let mut all: Vec<Gif> = have.iter().filter(|gif| !added.iter().any(|new| new.url == gif.url)).cloned().collect();
   all.extend(added.iter().cloned());
   let body = json::object([("settings", json::string(&logic::to_base64(&logic::encode(&all))))]);
   let sent = send(Write {
      method: WriteMethod::Patch,
      path:   SETTINGS.to_owned(),
      body:   Some(body),
   })
   .await;
   match sent {
      Ok(response) if (200..300).contains(&response.status) => {},
      Ok(response) => return format!("Import failed. Discord said no (HTTP {}).", response.status),
      Err(err) => return format!("Import failed. Could not reach Discord ({}).", err.name()),
   }
   let now_saved = saved().await.map_or(0, |gifs| gifs.len());
   let mut note = format!("Added {} GIFs. You now have {now_saved} favourites.", added.len());
   if left_out > 0 {
      note.push_str(&format!(" {left_out} more were left out by the import limit; run it again to add them."));
   }
   note
}

fn attachment(invocation: &Invocation) -> Option<&[u8]> {
   invocation.arguments.iter().find_map(|argument| {
      match &argument.value {
         OptionValue::Attachment(file) => Some(file.bytes.as_slice()),
         _ => None,
      }
   })
}

async fn guarded(run: impl Future<Output = String>) -> Outcome {
   if BUSY.get() {
      return Outcome::Reply("A GIF export or import is already running.".to_owned());
   }
   BUSY.set(true);
   let note = run.await;
   BUSY.set(false);
   Outcome::Reply(note)
}

struct GifTransfer;

#[sunbird_sdk::plugin(
   platform: "desktop",
   tags: Hook,
   settings: Options,
   grants: [discord_read, discord_write],
   description: "Adds /gifexport and /gifimport, which save your favourite GIFs to a file and add them back from one",
   warning: "/gifimport adds GIFs to your favourites list",
   version: "0.1.0",
   author: "HaloCord (from TestCord's GifTransfer)",
   enabled: false,
)]
impl Plugin for GifTransfer {
   async fn init() -> Result<(), String> {
      let export = declare_command(
         Hook::Export.into(),
         "gifexport",
         "Save your favourite GIFs to a file",
         None,
         &CommandShape::Options(Vec::new()),
      )
      .map_err(|err| format!("/gifexport: {err:?}"))?;
      let import = declare_command(
         Hook::Import.into(),
         "gifimport",
         "Add favourite GIFs from an export file",
         None,
         &CommandShape::Options(vec![CommandOption {
            name: "file".to_owned(),
            description: "A .json file from /gifexport or TestCord's GifTransfer".to_owned(),
            kind: OptionKind::Attachment,
            required: true,
            ..Default::default()
         }]),
      )
      .map_err(|err| format!("/gifimport: {err:?}"))?;
      COMMANDS.set(vec![export, import]);
      Ok(())
   }

   async fn invoked(tag: Hook, invocation: Invocation, _place: Place) -> Outcome {
      match tag {
         Hook::Export => guarded(export()).await,
         Hook::Import => {
            let Some(bytes) = attachment(&invocation).map(<[u8]>::to_vec) else {
               return Outcome::Reply("Pick the export file to import.".to_owned());
            };
            guarded(async move { import(&bytes).await }).await
         },
      }
   }
}
