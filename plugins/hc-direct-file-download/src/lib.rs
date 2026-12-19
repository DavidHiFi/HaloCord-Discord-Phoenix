mod logic;

use std::cell::RefCell;

use sunbird::plugin::{
   entities::Message,
   http::{
      Method,
      Request,
      fetch,
      open_url,
   },
   ui::{
      Action,
      Choice,
      MessageAction,
      add_message_action,
      choose,
      save_file,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "label",
      title = "Menu label",
      description = "The text of the download action on a message",
      default = "Download Attachment"
   )]
   label: String,
   #[setting(
      key = "browserFallback",
      title = "Open the browser if the download fails",
      description = "Let the browser try the original attachment link",
      default = true
   )]
   browser_fallback: bool,
}

thread_local! {
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
}

struct Attachment {
   name: String,
   sources: Vec<String>,
}

fn attachments(message: &Message) -> Vec<Attachment> {
   message.attachments().into_iter().filter_map(|file| {
      let sources = logic::sources(file.url().as_deref(), file.proxy_url().as_deref());
      (!sources.is_empty()).then(|| Attachment {
         name: logic::file_name(file.filename().as_deref()),
         sources,
      })
   }).collect()
}

fn add_row(label: String) -> Result<(), String> {
   ROW.set(None);
   let row = MessageAction {
      row: Choice { label, icon: None, danger: false },
      priority: 0,
      conditional: true,
      children: Vec::new(),
   };
   let action = add_message_action(0, &row).map_err(|err| err.name().to_owned())?;
   ROW.set(Some(action));
   Ok(())
}

async fn download(attachment: &Attachment, browser_fallback: bool) {
   for source in &attachment.sources {
      let request = Request {
         method: Method::Get,
         url: source.clone(),
         headers: Vec::new(),
         body: None,
      };
      if let Ok(response) = fetch(request).await
         && response.status == 200
      {
         match save_file(attachment.name.clone(), response.body).await {
            Ok(true) => toast("Attachment saved"),
            Ok(false) => (),
            Err(_) => toast("Could not save the attachment"),
         }
         return;
      }
   }

   if browser_fallback
      && let Some(source) = attachment.sources.first()
      && open_url(source).is_ok()
   {
      toast("Opened the attachment in your browser");
      return;
   }
   toast("Could not download the attachment");
}

struct DirectFileDownload;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [http],
   description: "Saves an individual attachment to your computer",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for DirectFileDownload {
   async fn init() -> Result<(), String> {
      add_row(Options::load().label)
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::Label) {
         let _ = add_row(settings.label);
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      !attachments(message).is_empty()
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let files = attachments(message);
      let index = match files.as_slice() {
         [] => return,
         [_] => 0,
         _ => {
            let rows = files.iter().enumerate().map(|(index, file)| Choice {
               label: format!("{} · {}", index + 1, file.name),
               icon: None,
               danger: false,
            }).collect();
            let Some(index) = choose(Some("Download which attachment?".to_owned()), None, rows).await
            else { return };
            index as usize
         },
      };

      if let Some(file) = files.get(index) {
         download(file, Options::load().browser_fallback).await;
      }
   }
}
