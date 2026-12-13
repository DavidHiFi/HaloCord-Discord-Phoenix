mod logic;

use std::cell::RefCell;

use logic::{
   Crc,
   Method,
   Zip,
};
use miniz_oxide::deflate::core::{
   CompressorOxide,
   TDEFLFlush,
   TDEFLStatus,
   compress,
   create_comp_flags_from_zip_params,
};
use sunbird::plugin::{
   commands::{
      Branch,
      Command,
      CommandOption,
      CommandShape,
      File,
      Invocation,
      OptionKind,
      OptionValue,
      Outcome,
      Subcommand,
      declare_command,
      pick_files,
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
      sleep,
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

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Limit {
   #[choice(value = "10", label = "10 MB (free)")]
   Free,
   #[choice(value = "50", label = "50 MB (Nitro Basic)")]
   Basic,
   #[choice(value = "500", label = "500 MB (Nitro)")]
   Nitro,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "extensions",
      title = "Kinds to zip",
      description = "File endings /zip auto always zips, split by commas",
      default = ".psd,.blend,.exe,.dmg,.app,.apk,.iso"
   )]
   extensions: String,
   #[setting(
      key = "uploadLimit",
      title = "Your upload limit",
      description = "/zip auto zips anything bigger, and a zip over it is not sent",
      default = Limit::Free
   )]
   limit:      Limit,
   #[setting(
      key = "shrink",
      title = "Shrink files",
      description = "Pack files smaller. Off is faster. Pictures, videos and zips stay as is",
      default = true
   )]
   shrink:     bool,
   #[setting(
      key = "askFirst",
      title = "Ask before sending",
      description = "Show a yes or no box with the zip's name and size before it is sent here",
      default = true
   )]
   ask_first:  bool,
}

/// Bytes packed between two waits; each wait hands the CPU back to Sunbird, which stops plugin
/// code that runs 5 s straight.
const STEP: usize = 1 << 20;

thread_local! {
   static COMMAND: RefCell<Option<Command>> = const { RefCell::new(None) };
   static BUSY: RefCell<bool> = const { RefCell::new(false) };
}

fn log(text: &str) {
   write(Level::Warn, &format!("auto-zipper: {text}"));
}

const fn limit_bytes(limit: Limit) -> usize {
   match limit {
      Limit::Free => 10 << 20,
      Limit::Basic => 50 << 20,
      Limit::Nitro => 500 << 20,
   }
}

fn text_option(name: &str, description: &str) -> CommandOption {
   CommandOption {
      name: name.to_owned(),
      description: description.to_owned(),
      kind: OptionKind::Text,
      required: false,
      ..Default::default()
   }
}

fn declare() -> Result<(), String> {
   let named = || text_option("name", "The zip's name. Left out: the file's name, or files");
   let text = || text_option("text", "A message to send with the zip");
   // A picker opens for every file option, so each count is its own subcommand.
   let mut branches: Vec<Branch> = (logic::FEWEST..=logic::MOST)
      .map(|count| {
         let mut options: Vec<CommandOption> = (1..=count)
            .map(|at| CommandOption {
               name: format!("file{at}"),
               description: format!("File {at} of {count}"),
               kind: OptionKind::Attachment,
               required: true,
               ..Default::default()
            })
            .collect();
         options.push(named());
         options.push(text());
         let plural = if count == 1 { "" } else { "s" };
         Branch::Subcommand(Subcommand {
            name: count.to_string(),
            description: format!("Zip {count} file{plural} you pick into one and send it here"),
            options,
         })
      })
      .collect();
   branches.push(Branch::Subcommand(Subcommand {
      name:        "pick".to_owned(),
      description: "Pick several files at once, zip them and send the zip here (Linux)".to_owned(),
      options:     vec![named(), text()],
   }));
   branches.push(Branch::Subcommand(Subcommand {
      name:        "auto".to_owned(),
      description: "Send a file, zipped first if it is a kind on your list or too big".to_owned(),
      options:     vec![
         CommandOption {
            name: "file".to_owned(),
            description: "The file to send".to_owned(),
            kind: OptionKind::Attachment,
            required: true,
            ..Default::default()
         },
         text(),
      ],
   }));
   let command = declare_command(
      0,
      "zip",
      "Zip files into one and send it here",
      None,
      &CommandShape::Subcommands(branches),
   )
   .map_err(|err| format!("/zip: {err:?}"))?;
   COMMAND.set(Some(command));
   Ok(())
}

/// `data` packed with deflate, or `None` when that would not make it smaller.
async fn deflate(data: &[u8]) -> Option<Vec<u8>> {
   let flags = create_comp_flags_from_zip_params(6, -15, 0);
   let mut compressor = Box::new(CompressorOxide::new(flags));
   let mut out = Vec::with_capacity(data.len() / 2 + 64);
   let mut buffer = vec![0u8; 64 << 10];
   let mut at = 0;
   let mut since_wait = 0;
   loop {
      let end = (at + STEP).min(data.len());
      let flush = if end == data.len() { TDEFLFlush::Finish } else { TDEFLFlush::None };
      let (status, used, made) = compress(&mut compressor, &data[at..end], &mut buffer, flush);
      out.extend_from_slice(&buffer[..made]);
      at += used;
      since_wait += used;
      match status {
         TDEFLStatus::Done => break,
         TDEFLStatus::Okay => {},
         TDEFLStatus::BadParam | TDEFLStatus::PutBufFailed => return None,
      }
      if out.len() >= data.len() {
         return None;
      }
      if since_wait >= STEP {
         since_wait = 0;
         sleep(1).await;
      }
   }
   (out.len() < data.len()).then_some(out)
}

async fn checksum(data: &[u8]) -> u32 {
   let mut crc = Crc::default();
   for piece in data.chunks(STEP * 8) {
      crc.update(piece);
      sleep(1).await;
   }
   crc.value()
}

/// One zip of `files`, each under its own safe and distinct name.
async fn build(files: Vec<File>, shrink: bool) -> Result<Vec<u8>, String> {
   let names: Vec<String> = files.iter().map(|file| file.filename.clone()).collect();
   let mut zip = Zip::new(logic::dos_stamp(now()));
   for (file, name) in files.into_iter().zip(logic::entry_names(&names)) {
      let crc = checksum(&file.bytes).await;
      let packed = if shrink && logic::worth_shrinking(&name) {
         deflate(&file.bytes).await
      } else {
         None
      };
      let added = match &packed {
         Some(packed) => zip.add(&name, Method::Deflated, crc, file.bytes.len(), packed),
         None => zip.add(&name, Method::Stored, crc, file.bytes.len(), &file.bytes),
      };
      added.ok_or("the files are too big for one zip")?;
      sleep(1).await;
   }
   zip.finish().ok_or_else(|| "the files are too big for one zip".to_owned())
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
   choose(Some("Auto Zipper".to_owned()), Some(question), options).await == Some(0)
}

async fn upload(channel: u64, text: &str, file: Upload) -> Result<(), String> {
   let request = Write {
      method: WriteMethod::Post,
      path:   format!("/channels/{channel}/messages"),
      body:   Some(logic::payload(text, &file.filename)),
   };
   match send_multipart(request, vec![file]).await {
      Ok(response) if (200..300).contains(&response.status) => Ok(()),
      Ok(response) if response.status == 413 => Err("Discord said it is too big".to_owned()),
      Ok(response) => Err(format!("Discord refused it ({})", response.status)),
      Err(err) => Err(err.name().to_owned()),
   }
}

struct Asked {
   files: Vec<File>,
   name:  String,
   text:  String,
}

fn read(invocation: Invocation) -> Asked {
   let mut asked = Asked {
      files: Vec::new(),
      name:  String::new(),
      text:  String::new(),
   };
   for argument in invocation.arguments {
      match argument.value {
         OptionValue::Attachment(file) => asked.files.push(file),
         OptionValue::Text(value) if argument.name == "name" => asked.name = value,
         OptionValue::Text(value) if argument.name == "text" => asked.text = value,
         _ => {},
      }
   }
   asked
}

async fn run(invocation: Invocation, place: Place) -> Result<String, String> {
   let channel = place.channel.ok_or("open the chat to send it to first")?;
   let account = current_user();
   let options = Options::load();
   let limit = limit_bytes(options.limit);
   let path = invocation.path.clone();
   let wanted = logic::count(&path);
   let mode = path.first().map(String::as_str).unwrap_or_default().to_owned();
   let mut asked = read(invocation);
   if mode == "pick" {
      asked.files = pick_files().await.ok_or(
         "no files were picked. The several-files picker only works on Linux for now: use /zip 3 \
          and so on instead",
      )?;
   } else if let Some(count) = wanted {
      if asked.files.len() != count as usize {
         return Err("not every file was picked".to_owned());
      }
   } else if mode != "auto" {
      return Err("pick how many files, like /zip 3".to_owned());
   }
   if asked.files.is_empty() {
      return Err("no files to zip".to_owned());
   }
   let file = if mode == "auto" {
      let file = asked.files.remove(0);
      let kinds = logic::kinds(&options.extensions);
      if logic::should_zip(&file.filename, file.bytes.len(), &kinds, limit) {
         asked.files = vec![file];
         None
      } else {
         Some(Upload {
            filename:     logic::safe_name(&file.filename),
            content_type: logic::content_type(&file.content_type),
            bytes:        file.bytes,
         })
      }
   } else {
      None
   };
   let count = if file.is_some() { 1 } else { asked.files.len() };
   let file = match file {
      Some(file) => file,
      None => {
         let names: Vec<String> = asked.files.iter().map(|file| file.filename.clone()).collect();
         let name = logic::zip_name(&asked.name, &names);
         toast(&format!("Zipping {name}..."));
         Upload {
            filename:     name,
            content_type: "application/zip".to_owned(),
            bytes:        build(std::mem::take(&mut asked.files), options.shrink).await?,
         }
      },
   };
   if file.bytes.len() > limit {
      return Err(format!(
         "{} is {}, over your upload limit. Big File Upload can put it on a file host",
         file.filename,
         logic::size(file.bytes.len())
      ));
   }
   let still_here = || current_place().channel == Some(channel) && current_user() == account;
   if !still_here() {
      return Ok("You left the chat while the zip was made, so nothing was sent.".to_owned());
   }
   if options.ask_first {
      if !confirm(logic::question(&file.filename, count, file.bytes.len())).await {
         return Ok("Nothing was sent.".to_owned());
      }
      if !still_here() {
         return Ok("You left the chat, so nothing was sent.".to_owned());
      }
   }
   let name = file.filename.clone();
   upload(channel, &asked.text, file).await?;
   Ok(format!("Sent {name}."))
}

struct AutoZipper;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   enabled: false,
   warning: "/zip sends the zip it makes to the open chat as you, after asking",
   description: "Auto Zipper: /zip packs files you pick into one zip and sends it here",
   version: "0.1.0",
   author: "Halo (from Equicord's AutoZipper)",
)]
impl Plugin for AutoZipper {
   async fn init() -> Result<(), String> {
      declare()
   }

   async fn invoked(_tag: u32, invocation: Invocation, place: Place) -> Outcome {
      if BUSY.replace(true) {
         return Outcome::Reply("Still zipping the last files; try again in a moment.".to_owned());
      }
      let result = run(invocation, place).await;
      BUSY.set(false);
      // A toast, since Sunbird stops waiting for a command's answer after 10 s.
      match result {
         Ok(done) => toast(&done),
         Err(reason) => {
            log(&reason);
            toast(&format!("No zip: {reason}"));
         },
      }
      Outcome::None
   }
}
