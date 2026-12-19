//! StreamProof: keeps Halo's stream preview, the still people see before they watch, from being
//! uploaded, and puts HaloCord's shield in the title bar.
//!
//! - Phoenix sends the preview with `POST /streams/{key}/preview`; while "Hide your stream's
//!   preview" is on, that request is dropped before it leaves.
//! - The shield holds Sunbird's `streamer-mode` switch, so Discord's own Streamer Mode (hidden
//!   invites, personal details, sounds and notifications) is on while it is pressed. Pressed again,
//!   Streamer Mode goes back off unless something else still holds it or it was changed by hand
//!   since. A Sunbird without that switch answers `not-found-in-this-build`, and the shield says it
//!   needs the newer build instead of failing.
//! - While the shield is on and "Black out your stream" is on, it also holds Sunbird's
//!   `hide-from-capture` switch, so Discord's windows show black in screen shares, recordings and
//!   screenshots (the original's Native Content Protection). An older Sunbird without that switch
//!   only logs it once.

mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::{
   discord_write_handler::RequestVerdict,
   ui_handler::Event as UiEvent,
};
use logic::Press;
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
   tweaks::{
      Held,
      take,
   },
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
      UiError,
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
   hide_preview:  bool,
   #[setting(
      key = "headerShield",
      title = "Shield in the title bar",
      description = "A shield button in the title bar that turns Discord's Streamer Mode on, and \
                     back off on a second press. Needs a HaloCord with the Streamer Mode switch for \
                     plugins",
      default = true
   )]
   header_shield: bool,
   #[setting(
      key = "blackoutStream",
      title = "Black out your stream",
      description = "While the shield is on, Discord's windows show black in your screen share, \
                     recordings and screenshots, so nothing in Discord leaks if you share a whole \
                     screen. Windows 10 2004 or later",
      default = true
   )]
   blackout_stream: bool,
}

const SHIELD: u32 = 1;

struct Shown {
   node:     Node,
   _mounted: Mounted,
}

thread_local! {
   static HOOK: RefCell<Option<Interceptor>> = const { RefCell::new(None) };
   static DROPPED: Cell<u32> = const { Cell::new(0) };
   static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
   static BLACKOUT: RefCell<Option<Held>> = const { RefCell::new(None) };
   static BLACKOUT_REFUSED: Cell<bool> = const { Cell::new(false) };
}

fn holding() -> bool {
   HELD.with_borrow(Option::is_some)
}

/// Holds or lets go of `hide-from-capture` to match the shield and the setting.
fn sync_blackout(setting: bool) {
   let want = logic::wants_blackout(holding(), setting);
   if !want {
      if BLACKOUT.take().is_some() {
         write(Level::Info, "stream-proof: Discord shows in captures again");
      }
      return;
   }
   if BLACKOUT.with_borrow(Option::is_some) {
      return;
   }
   match take(logic::BLACKOUT_TWEAK) {
      Ok(held) => {
         BLACKOUT.set(Some(held));
         write(Level::Info, "stream-proof: Discord blacked out in captures");
      },
      Err(err) => {
         if !BLACKOUT_REFUSED.replace(true) {
            write(Level::Warn, &format!("stream-proof: no blackout: {}", err.name()));
         }
      },
   }
}

fn look(on: bool) -> Component {
   Component::Button(Button {
      label:    logic::shield_label(on).to_owned(),
      icon:     Some(Icon::Mana("Shield".to_owned())),
      style:    ButtonStyle::Icon,
      active:   on,
      disabled: false,
   })
}

fn redraw() {
   let on = holding();
   SHOWN.with_borrow(|shown| {
      if let Some(shown) = shown {
         let _ = shown.node.update(&look(on));
      }
   });
}

fn show(on: bool) {
   SHOWN.set(None);
   if !on {
      // The shield going away lets Streamer Mode go too, as a press would.
      if HELD.take().is_some() {
         write(Level::Info, "stream-proof: shield removed, Streamer Mode let go");
      }
      BLACKOUT.set(None);
      return;
   }
   let placed = Node::create(SHIELD, &look(holding()))
      .and_then(|node| Ok((mount("title-bar", &node).or_else(|_| mount(Slot::HeaderActions.name(), &node))?, node)));
   match placed {
      Ok((mounted, node)) => {
         write(Level::Info, "stream-proof: shield in the title bar");
         SHOWN.set(Some(Shown { node, _mounted: mounted }));
      },
      Err(err) => write(Level::Warn, &format!("stream-proof: no title bar shield: {}", err.name())),
   }
}

fn press() {
   match logic::press(holding()) {
      Press::Release => {
         HELD.set(None);
         write(Level::Info, "stream-proof: shield off, Streamer Mode let go");
         toast(logic::RELEASED);
      },
      Press::Take => match take(logic::TWEAK) {
         Ok(held) => {
            HELD.set(Some(held));
            write(Level::Info, "stream-proof: shield on, Streamer Mode held");
            toast(logic::TAKEN);
         },
         Err(err) => {
            let missing = matches!(err, UiError::NotFoundInThisBuild);
            write(Level::Warn, &format!("stream-proof: Streamer Mode refused: {}", err.name()));
            toast(&logic::refused(missing, err.name()));
         },
      },
   }
   sync_blackout(Options::load().blackout_stream);
   redraw();
}

struct StreamProof;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write],
   description: "StreamProof: hides your Go Live preview from others, and a shield in the title bar turns Streamer Mode on and blacks Discord out of captures",
   version: "0.3.0",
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
      show(Options::load().header_shield);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      match key {
         OptionsKey::HeaderShield => show(settings.header_shield),
         OptionsKey::BlackoutStream => sync_blackout(settings.blackout_stream),
         _ => {},
      }
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      // A press queued before the shield was switched off finds it gone and does nothing.
      if tag == SHIELD
         && matches!(event, UiEvent::Press)
         && Options::load().header_shield
         && SHOWN.with_borrow(Option::is_some)
      {
         press();
      }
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
