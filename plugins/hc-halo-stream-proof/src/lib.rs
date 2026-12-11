//! StreamProof: keeps Halo's stream preview, the still people see before they watch, from being
//! uploaded. Phoenix sends it with `POST /streams/{key}/preview`; while "Hide your stream's
//! preview" is on, that request is dropped before it leaves. The rest of HaloCord's StreamProof
//! (streamer mode's hidden invites, personal details, sounds and notifications) is Phoenix's own
//! Streamer Mode; see the README.

mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::{
   discord_write_handler::RequestVerdict,
   ui_handler::Event,
};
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
   log::{
      Level,
      write,
   },
   settings,
   types::{
      Icon,
      Place,
   },
   ui::{
      Button,
      ButtonStyle,
      Component,
      Mounted,
      Node,
      mount,
      toast,
   },
};
use sunbird_sdk::Slot;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "hidePreview",
      title = "Hide your stream's preview",
      description = "No still of your stream is uploaded, so people see no preview before they \
                     watch. Wins over StreamEnhancer's custom preview. A still already uploaded \
                     stays until the stream ends",
      default = false
   )]
   hide_preview: bool,
   #[setting(
      key = "showButton",
      title = "Button by your name",
      description = "A switch beside your mute and deafen buttons that hides or shows your \
                     stream's preview",
      default = true
   )]
   show_button:  bool,
}

/// The account row button.
const PREVIEW: u32 = 1;
const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/><path d="M3 3l18 18"/></svg>"#;

thread_local! {
   static HOOK: RefCell<Option<Interceptor>> = const { RefCell::new(None) };
   static DROPPED: Cell<u32> = const { Cell::new(0) };
   static BUTTON: RefCell<Option<(Node, Mounted)>> = const { RefCell::new(None) };
}

fn look(hidden: bool) -> Component {
   Component::Button(Button {
      label:    if hidden {
         "Stream preview: hidden"
      } else {
         "Stream preview: shown"
      }
      .to_owned(),
      icon:     Some(Icon::Svg(ICON.to_owned())),
      style:    ButtonStyle::Icon,
      active:   hidden,
      disabled: false,
   })
}

fn refresh() {
   let look = look(Options::load().hide_preview);
   BUTTON.with_borrow(|button| {
      if let Some((node, _)) = button {
         let _ = node.update(&look);
      }
   });
}

fn sync_button(show: bool) {
   let placed = show
      .then(|| {
         Node::create(PREVIEW, &look(Options::load().hide_preview))
            .and_then(|node| {
               mount(Slot::AccountActions.name(), &node).map(|mounted| (node, mounted))
            })
            .inspect_err(|err| {
               write(Level::Info, &format!("stream-proof: no button: {}", err.name()));
            })
            .ok()
      })
      .flatten();
   BUTTON.with_borrow_mut(|button| *button = placed);
}

struct StreamProof;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   description: "Hides your Go Live preview from others: no still of your stream is uploaded",
   version: "0.1.0",
   author: "Halo",
)]
impl Plugin for StreamProof {
   async fn init() -> Result<(), String> {
      let hook = intercept_requests(0, &Route {
         method:   Some(Method::Post),
         endpoint: Endpoint::Path(Pattern {
            prefix: "/streams/".to_owned(),
            suffix: Some("/preview".to_owned()),
         }),
      });
      HOOK.set(Some(hook));
      sync_button(Options::load().show_button);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::ShowButton) {
         sync_button(options.show_button);
      } else {
         refresh();
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag != PREVIEW || !matches!(event, Event::Press) {
         return;
      }
      let hidden = !Options::load().hide_preview;
      settings::set("hidePreview", &settings::Value::Switch(hidden));
      refresh();
      toast(if hidden {
         "Stream preview hidden"
      } else {
         "Stream preview shown"
      });
   }

   fn discord_request(_tag: u32, request: Request, _body: &Body) -> RequestVerdict {
      if request.method != Method::Post
         || !logic::is_preview_upload("POST", &request.path)
         || !Options::load().hide_preview
      {
         return RequestVerdict::Keep;
      }
      let count = DROPPED.get().saturating_add(1);
      DROPPED.set(count);
      if logic::log_drop(count) {
         write(Level::Info, &format!("stream-proof: kept your stream's preview from being uploaded ({count} so far)"));
      }
      RequestVerdict::Drop
   }
}
