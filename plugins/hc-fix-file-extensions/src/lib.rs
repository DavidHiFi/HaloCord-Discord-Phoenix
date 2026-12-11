//! Fix File Extensions: renames uploads whose ending Discord cannot preview
//! (`.mkv`, `.bmp`, `.aac` and more) to a close one it can, so they play or
//! show inline.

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
   entities::Body,
};
use sunbird_sdk::Api;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "builtIn",
      title = "Use the usual swaps",
      description = "Video like .mkv and .avi becomes .mp4, pictures like .bmp become .jpg, audio \
                     like .aac becomes .ogg, and more",
      default = true
   )]
   built_in: bool,
   #[setting(
      key = "extra",
      title = "Your own swaps",
      description = "Pairs like .webp=.png, .heic=.jpg. These win over the usual ones",
      default = ""
   )]
   extra:    String,
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Upload,
   Message,
}

thread_local! {
   static HOOKS: RefCell<Vec<Interceptor>> = const { RefCell::new(Vec::new()) };
}

fn rename_uploads(body: &Body) {
   let options = Options::load();
   let extra = logic::extra(&options.extra);
   for upload in body.uploads() {
      let Some(name) = upload.filename() else {
         continue;
      };
      if let Some(new) = logic::fixed(&name, options.built_in, &extra) {
         let _ = upload.set_filename(&new);
      }
   }
}

/// The message names each file by its upload, so it follows the new name.
fn follow_uploads(body: &Body) {
   let options = Options::load();
   let extra = logic::extra(&options.extra);
   for message in body.messages() {
      for attachment in message.attachments() {
         let (Some(uploaded), Some(name)) = (attachment.uploaded_filename(), attachment.filename())
         else {
            continue;
         };
         let Some(last) = uploaded.rsplit('/').next().filter(|last| !last.is_empty()) else {
            continue;
         };
         if last != name
            && logic::fixed(&name, options.built_in, &extra).is_some_and(|new| new == last)
         {
            let _ = attachment.set_filename(last);
         }
      }
   }
}

struct FixFileExtensions;

#[sunbird_sdk::plugin(
   name: "Fix File Extensions",
   settings: Options,
   tags: Hook,
   grants: [discord_write],
   enabled: false,
   description: "Renames uploads with endings Discord cannot preview to ones it can",
   version: "0.1.0",
   author: "HaloCord (from TestCord's FixFileExtensions)",
)]
impl Plugin for FixFileExtensions {
   async fn init() -> Result<(), String> {
      let upload = intercept_requests(Hook::Upload.into(), &Route {
         method:   Some(Method::Post),
         endpoint: Api::Attachments.into(),
      });
      let message = intercept_requests(Hook::Message.into(), &Route {
         method:   Some(Method::Post),
         endpoint: Api::Messages.into(),
      });
      HOOKS.set(vec![upload, message]);
      Ok(())
   }

   fn discord_request(tag: Hook, _request: Request, body: &Body) -> RequestVerdict {
      match tag {
         Hook::Upload => rename_uploads(body),
         Hook::Message => follow_uploads(body),
      }
      RequestVerdict::Keep
   }
}
