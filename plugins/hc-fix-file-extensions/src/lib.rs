mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::discord_write_handler::RequestVerdict;
use sunbird::plugin::{
   discord::{
      Interceptor,
      Method,
      Request,
      Route,
   },
   discord_write::intercept_requests,
   entities::{
      Attachment,
      Body,
   },
};
use sunbird_sdk::Api;

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Upload,
   Message,
}

thread_local! {
   static HOOKS: RefCell<Vec<Interceptor>> = const { RefCell::new(Vec::new()) };
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "builtIn", title = "Use the usual swaps", description = "Rename familiar media extensions such as .mkv to .mp4. This does not convert the file.", default = true)]
   built_in: bool,
   #[setting(key = "extra", title = "Your own swaps", description = "Enter .webp=.png, .heic=.jpg or one pair per line. These take priority.", default = "")]
   extra: String,
}

fn rename(attachment: &Attachment, options: &Options) {
   if let Some(filename) = attachment.filename()
      && let Some(fixed) = logic::mapped(&filename, options.built_in, &options.extra)
   {
      let _ = attachment.set_filename(&fixed);
   }
}

struct FixFileExtensions;

#[sunbird_sdk::plugin(
   grants: [discord_write],
   settings: Options,
   enabled: false,
   description: "Renames some uploads so Discord can preview them",
   version: "0.1.2",
   author: "HaloCord (from Equicord's FixFileExtensions by thororen)",
   tags: Hook,
)]
impl Plugin for FixFileExtensions {
   async fn init() -> Result<(), String> {
      HOOKS.set(
         [
            (Hook::Upload, Method::Post, Api::Attachments),
            (Hook::Message, Method::Post, Api::Messages),
            (Hook::Message, Method::Patch, Api::Message),
         ]
         .into_iter()
         .map(|(tag, method, endpoint)| {
            intercept_requests(tag.into(), &Route {
               method: Some(method),
               endpoint: endpoint.into(),
            })
         })
         .collect(),
      );
      Ok(())
   }

   fn discord_request(tag: Hook, _request: Request, body: &Body) -> RequestVerdict {
      let options = Options::load();
      match tag {
         Hook::Upload => {
            for attachment in body.uploads() {
               rename(&attachment, &options);
            }
         },
         Hook::Message => {
            for message in body.messages() {
               for attachment in message.attachments() {
                  // A message edit can also carry attachments that were already sent.
                  if attachment.uploaded_filename().is_some() {
                     rename(&attachment, &options);
                  }
               }
            }
         },
      }
      RequestVerdict::Keep
   }
}
