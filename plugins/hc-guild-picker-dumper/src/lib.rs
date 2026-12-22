mod logic;

use std::cell::RefCell;

use logic::{
   Asset,
   Crc,
   Kind,
   Method,
   Zip,
};
use sunbird::plugin::{
   discord::get,
   host::{
      now,
      sleep,
   },
   http::{
      Method as HttpMethod,
      Request,
      fetch,
   },
   json::Value,
   ui::{
      Action,
      Choice,
      MenuAction,
      MenuTarget,
      add_menu_action,
      save_file,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "label",
      title = "Menu row name",
      description = "The name of the row in a server's right-click menu",
      default = "Download Emojis & Stickers"
   )]
   label:     String,
   #[setting(
      key = "emojiSize",
      title = "Emoji size",
      description = "The size each emoji is saved at, from 16 to 4096 pixels",
      default = 512.0
   )]
   size:      f64,
   #[setting(
      key = "animatedAsGif",
      title = "Keep animated emojis moving",
      description = "Save animated emojis as GIFs. Off saves a still PNG of each",
      default = true
   )]
   animated:  bool,
   #[setting(
      key = "lottie",
      title = "Include Lottie stickers",
      description = "Save Discord's own animated stickers as their Lottie JSON files",
      default = true
   )]
   lottie:    bool,
   #[setting(
      key = "folders",
      title = "Sort into folders",
      description = "Put emojis and stickers in their own folders when both are downloaded",
      default = true
   )]
   folders:   bool,
   #[setting(
      key = "progress",
      title = "Show progress",
      description = "Show a toast as the download starts and every 25 files",
      default = true
   )]
   progress:  bool,
}

const MENU: u32 = 0;
/// Bytes past which a zip would be too big for Windows' Save dialog through Sunbird.
const MOST_BYTES: usize = 250 << 20;

thread_local! {
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
   static BUSY: RefCell<bool> = const { RefCell::new(false) };
}

fn add_row(label: String) -> Result<(), String> {
   ROW.with_borrow_mut(|row| *row = None);
   let label = if label.trim().is_empty() { "Download Emojis & Stickers".to_owned() } else { label };
   let choice = |label: &str| Choice {
      label:  label.to_owned(),
      icon:   None,
      danger: false,
   };
   let row = MenuAction {
      row:         choice(&label),
      priority:    0,
      conditional: false,
      children:    vec![choice("Emojis"), choice("Stickers"), choice("Both")],
   };
   let action =
      add_menu_action(MENU, MenuTarget::Guild, &row).map_err(|err| format!("menu row: {}", err.name()))?;
   ROW.with_borrow_mut(|row| *row = Some(action));
   Ok(())
}

async fn read(path: String) -> Result<Value, String> {
   let response = get(path).await.map_err(|err| err.name().to_owned())?;
   if response.status != 200 {
      return Err(format!("HTTP {}", response.status));
   }
   Value::parse(&response.body).ok_or_else(|| "Discord sent something unreadable".to_owned())
}

fn id_of(item: &Value) -> Option<u64> {
   item.get("id")?.text()?.parse().ok()
}

fn name_of(item: &Value) -> String {
   item.get("name").and_then(|name| name.text()).unwrap_or_default()
}

async fn assets(guild: u64, kind: Kind, options: &Options) -> Result<Vec<Asset>, String> {
   let folders = options.folders && kind == Kind::Both;
   let mut list = Vec::new();
   if matches!(kind, Kind::Emojis | Kind::Both) {
      let size = logic::picture_size(options.size);
      for item in read(format!("/guilds/{guild}/emojis")).await?.items() {
         let Some(id) = id_of(&item) else { continue };
         let animated = item.get("animated").and_then(|flag| flag.boolean()).unwrap_or(false);
         let mut asset = logic::emoji(id, &name_of(&item), animated, !options.animated, size);
         if folders {
            asset.name = format!("emojis/{}", asset.name);
         }
         list.push(asset);
      }
   }
   if matches!(kind, Kind::Stickers | Kind::Both) {
      for item in read(format!("/guilds/{guild}/stickers")).await?.items() {
         let Some(id) = id_of(&item) else { continue };
         let format = item.get("format_type").and_then(|format| format.unsigned()).unwrap_or(1);
         let Some(mut asset) = logic::sticker(id, &name_of(&item), format, options.lottie) else { continue };
         if folders {
            asset.name = format!("stickers/{}", asset.name);
            if let Some((_, name)) = asset.fallback.as_mut() {
               *name = format!("stickers/{name}");
            }
         }
         list.push(asset);
      }
   }
   Ok(list)
}

async fn download(url: &str) -> Option<Vec<u8>> {
   let request = Request {
      method:  HttpMethod::Get,
      url:     url.to_owned(),
      headers: Vec::new(),
      body:    None,
   };
   let response = fetch(request).await.ok()?;
   let kind = response
      .headers
      .iter()
      .find(|(key, _)| key.eq_ignore_ascii_case("content-type"))
      .map(|(_, value)| value.as_str());
   logic::looks_like_file(response.status, kind, &response.body).then_some(response.body)
}

async fn guild_name(guild: u64) -> String {
   read(format!("/guilds/{guild}"))
      .await
      .ok()
      .and_then(|body| body.get("name")?.text())
      .unwrap_or_else(|| guild.to_string())
}

async fn dump(guild: u64, kind: Kind) -> Result<String, String> {
   let options = Options::load();
   let list = assets(guild, kind, &options).await?;
   if list.is_empty() {
      return Ok(format!("This server has no {}", kind.word()));
   }
   if options.progress {
      toast(&format!("Downloading {} files of {}…", list.len(), kind.word()));
   }
   let mut files = Vec::new();
   let mut failed = 0;
   let mut bytes = 0;
   for (at, asset) in list.iter().enumerate() {
      let mut got = download(&asset.url).await.map(|body| (asset.name.clone(), body));
      if got.is_none()
         && let Some((url, name)) = &asset.fallback
      {
         got = download(url).await.map(|body| (name.clone(), body));
      }
      match got {
         Some((name, body)) if bytes + body.len() <= MOST_BYTES => {
            bytes += body.len();
            files.push((name, body));
         },
         _ => failed += 1,
      }
      if options.progress && (at + 1) % 25 == 0 && at + 1 < list.len() {
         toast(&format!("Downloaded {} of {}", at + 1, list.len()));
      }
   }
   if files.is_empty() {
      return Err("none of the files could be downloaded".to_owned());
   }
   let names: Vec<String> = files.iter().map(|(name, _)| name.clone()).collect();
   let mut zip = Zip::new(logic::dos_stamp(now()));
   for ((_, body), name) in files.iter().zip(logic::distinct(&names)) {
      let mut crc = Crc::default();
      crc.update(body);
      zip.add(&name, Method::Stored, crc.value(), body.len(), body).ok_or("the files are too big for one zip")?;
      sleep(1).await;
   }
   let out = zip.finish().ok_or("the files are too big for one zip")?;
   let saved = files.len();
   match save_file(&logic::zip_name(&guild_name(guild).await, kind), &out).await {
      Ok(true) => Ok(logic::summary(kind, saved, failed)),
      Ok(false) => Ok("Download cancelled".to_owned()),
      Err(err) => Err(format!("could not save the zip ({})", err.name())),
   }
}

struct GuildPickerDumper;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_read, http],
   description: "Adds a row to a server's right-click menu that saves all its emojis, stickers or both as one zip",
   version: "0.1.0",
   author: "Halo (from Equicord's GuildPickerDumper)",
   enabled: false,
)]
impl Plugin for GuildPickerDumper {
   async fn init() -> Result<(), String> {
      add_row(Options::load().label)
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::Label) {
         let _ = add_row(settings.label);
      }
   }

   async fn menu_action(_tag: u32, child: Option<u32>, _target: MenuTarget, id: u64) {
      let kind = child.and_then(Kind::from_child).unwrap_or(Kind::Both);
      if BUSY.with_borrow(|busy| *busy) {
         toast("Emoji & sticker download: one is already running");
         return;
      }
      BUSY.with_borrow_mut(|busy| *busy = true);
      let done = dump(id, kind).await;
      BUSY.with_borrow_mut(|busy| *busy = false);
      match done {
         Ok(text) => toast(&text),
         Err(err) => toast(&format!("Emoji & sticker download: {err}")),
      }
   }
}
