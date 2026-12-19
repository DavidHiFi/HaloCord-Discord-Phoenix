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

fn rename(attachment: &Attachment) {
   if let Some(filename) = attachment.filename()
      && let Some(fixed) = logic::fixed_filename(&filename)
   {
      let _ = attachment.set_filename(&fixed);
   }
}

struct FixFileExtensions;

#[sunbird_sdk::plugin(
   grants: [discord_write],
   enabled: false,
   description: "Renames some uploads so Discord can preview them",
   version: "0.1.0",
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
      match tag {
         Hook::Upload => {
            for attachment in body.uploads() {
               rename(&attachment);
            }
         },
         Hook::Message => {
            for message in body.messages() {
               for attachment in message.attachments() {
                  // A message edit can also carry attachments that were already sent.
                  if attachment.uploaded_filename().is_some() {
                     rename(&attachment);
                  }
               }
            }
         },
      }
      RequestVerdict::Keep
   }
}
