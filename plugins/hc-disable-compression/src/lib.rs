mod logic;

use std::cell::RefCell;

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
   host::current_user,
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
      key = "uploadLimit",
      title = "Your upload limit",
      description = "A file over it is not sent, so it doesn't fail halfway",
      default = Limit::Free
   )]
   limit:     Limit,
   #[setting(
      key = "askFirst",
      title = "Ask before sending",
      description = "Show a yes or no box with the files' names and size before they are sent",
      default = true
   )]
   ask_first: bool,
}

thread_local! {
   static COMMAND: RefCell<Option<Command>> = const { RefCell::new(None) };
   static BUSY: RefCell<bool> = const { RefCell::new(false) };
}

fn log(text: &str) {
   write(Level::Warn, &format!("disable-compression: {text}"));
}

const fn limit_bytes(limit: Limit) -> usize {
   match limit {
      Limit::Free => 10 << 20,
      Limit::Basic => 50 << 20,
      Limit::Nitro => 500 << 20,
   }
}

fn extra_options() -> Vec<CommandOption> {
   vec![
      CommandOption {
         name: "text".to_owned(),
         description: "A message to send with the files".to_owned(),
         kind: OptionKind::Text,
         required: false,
         ..Default::default()
      },
      CommandOption {
         name: "spoiler".to_owned(),
         description: "Hide the files behind a spoiler".to_owned(),
         kind: OptionKind::Boolean,
         required: false,
         ..Default::default()
      },
   ]
}

fn declare() -> Result<(), String> {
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
         options.extend(extra_options());
         let plural = if count == 1 { "" } else { "s" };
         Branch::Subcommand(Subcommand {
            name: count.to_string(),
            description: format!("Send {count} file{plural} you pick here exactly as they are"),
            options,
         })
      })
      .collect();
   branches.push(Branch::Subcommand(Subcommand {
      name:        "pick".to_owned(),
      description: "Pick several files at once and send them here as they are (Linux)".to_owned(),
      options:     extra_options(),
   }));
   let command = declare_command(
      0,
      "sendraw",
      "Send files here without Discord shrinking or converting them",
      None,
      &CommandShape::Subcommands(branches),
   )
   .map_err(|err| format!("/sendraw: {err:?}"))?;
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
   choose(Some("Disable Compression".to_owned()), Some(question), options).await == Some(0)
}

async fn upload(channel: u64, text: &str, files: Vec<Upload>) -> Result<(), String> {
   let names: Vec<String> = files.iter().map(|file| file.filename.clone()).collect();
   let request = Write {
      method: WriteMethod::Post,
      path:   format!("/channels/{channel}/messages"),
      body:   Some(logic::payload(text, &names)),
   };
   match send_multipart(request, files).await {
      Ok(response) if (200..300).contains(&response.status) => Ok(()),
      Ok(response) if response.status == 413 => {
         Err("Discord said it is too big for your upload limit".to_owned())
      },
      Ok(response) => Err(format!("Discord refused it ({})", response.status)),
      Err(err) => Err(err.name().to_owned()),
   }
}

struct Asked {
   files:   Vec<File>,
   text:    String,
   spoiler: bool,
}

fn read(invocation: Invocation) -> Asked {
   let mut asked = Asked {
      files:   Vec::new(),
      text:    String::new(),
      spoiler: false,
   };
   for argument in invocation.arguments {
      match argument.value {
         OptionValue::Attachment(file) => asked.files.push(file),
         OptionValue::Text(value) if argument.name == "text" => asked.text = value,
         OptionValue::Boolean(value) if argument.name == "spoiler" => asked.spoiler = value,
         _ => {},
      }
   }
   asked
}

async fn run(invocation: Invocation, place: Place) -> Result<String, String> {
   let channel = place.channel.ok_or("open the chat to send it to first")?;
   let account = current_user();
   let options = Options::load();
   let path = invocation.path.clone();
   let wanted = logic::count(&path);
   let pick = path.first().is_some_and(|name| name == "pick");
   let mut asked = read(invocation);
   if pick {
      asked.files = pick_files().await.ok_or(
         "no files were picked. The several-files picker only works on Linux for now: use \
          /sendraw 3 and so on instead",
      )?;
      if asked.files.len() > logic::MOST as usize {
         return Err(format!("Discord takes at most {} files at once", logic::MOST));
      }
   } else if let Some(count) = wanted {
      if asked.files.len() != count as usize {
         return Err("not every file was picked".to_owned());
      }
   } else {
      return Err("pick how many files, like /sendraw 1".to_owned());
   }
   if asked.files.is_empty() {
      return Err("no files to send".to_owned());
   }
   let files: Vec<Upload> = asked
      .files
      .into_iter()
      .map(|file| Upload {
         filename:     logic::sent_name(&file.filename, asked.spoiler),
         content_type: logic::content_type(&file.content_type),
         bytes:        file.bytes,
      })
      .collect();
   let sizes: Vec<(String, usize)> =
      files.iter().map(|file| (file.filename.clone(), file.bytes.len())).collect();
   if let Some((name, bytes)) = logic::too_big(&sizes, limit_bytes(options.limit)) {
      return Err(format!(
         "{name} is {}, over your upload limit. Big File Upload can put it on a file host",
         logic::size(*bytes)
      ));
   }
   let names: Vec<String> = sizes.iter().map(|(name, _)| name.clone()).collect();
   let total = sizes.iter().map(|(_, bytes)| bytes).sum();
   let still_here = || current_place().channel == Some(channel) && current_user() == account;
   if !still_here() {
      return Ok("You left the chat, so nothing was sent.".to_owned());
   }
   if options.ask_first {
      if !confirm(logic::question(&names, total)).await {
         return Ok("Nothing was sent.".to_owned());
      }
      if !still_here() {
         return Ok("You left the chat, so nothing was sent.".to_owned());
      }
   }
   toast("Sending as is...");
   upload(channel, &asked.text, files).await?;
   Ok(match names.as_slice() {
      [only] => format!("Sent {only} as it is."),
      _ => format!("Sent {} files as they are.", names.len()),
   })
}

struct DisableCompression;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   enabled: false,
   warning: "/sendraw sends the files you pick to the open chat as you, after asking",
   description: "Disable Compression: /sendraw sends files here without Discord shrinking them",
   version: "0.1.0",
   author: "Halo (from TestCord's DisableCompression)",
)]
impl Plugin for DisableCompression {
   async fn init() -> Result<(), String> {
      declare()
   }

   async fn invoked(_tag: u32, invocation: Invocation, place: Place) -> Outcome {
      if BUSY.replace(true) {
         return Outcome::Reply("Still sending the last files; try again in a moment.".to_owned());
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
