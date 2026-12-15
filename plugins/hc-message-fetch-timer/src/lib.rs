mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use exports::sunbird::plugin::discord_write_handler::RequestVerdict;
use sunbird::plugin::{
   discord::{
      Interceptor,
      Method,
      Request,
      Route,
   },
   discord_write::{
      intercept_requests,
      intercept_responses,
   },
   entities::Body,
   host::now,
   ui::{
      Decorator,
      Glyph,
      GlyphArt,
      Piece,
      Rendered,
      decorate,
   },
};
use sunbird_sdk::Decoration;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "showIcon", title = "Show fetch time icon", description = "Show the fetch time beside the channel name", default = true)]
   show_icon:  bool,
   #[setting(key = "showMs", title = "Show milliseconds", description = "Show milliseconds in timing", default = true)]
   show_ms:    bool,
   #[setting(key = "iconColor", title = "Icon color", description = "Hex colour of the time, like #00d166", default = "#00d166")]
   icon_color: String,
}

const GREEN: u32 = 0xFF00_D166;
const CLOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill-rule="evenodd" d="M12 2a10 10 0 1 0 0 20a10 10 0 1 0 0-20zm-1 5h2v5.4l3.6 2.1l-1 1.7L11 13.6z"/></svg>"#;

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Row,
   Sent,
   Back,
}

#[derive(Default)]
struct State {
   /// When each channel's messages request went out.
   started: HashMap<u64, u64>,
   /// How long each channel's first load took, in ms.
   timed:   HashMap<u64, u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   static ROW: RefCell<Option<Decorator>> = const { RefCell::new(None) };
   static HOOKS: RefCell<Vec<Interceptor>> = const { RefCell::new(Vec::new()) };
}

fn messages() -> Route {
   Route {
      method:   Some(Method::Get),
      endpoint: sunbird_sdk::Api::Messages.into(),
   }
}

fn redraw(id: Option<u64>) {
   ROW.with_borrow(|row| {
      if let Some(row) = row {
         row.invalidate(id);
      }
   });
}

struct MessageFetchTimer;

#[sunbird_sdk::plugin(
   settings: Options,
   tags: Hook,
   grants: [discord_write],
   description: "Shows how long a channel's messages took to load, beside the channel's name. Only watches; it never changes or sends a request",
   version: "0.1.1",
   author: "DavidHiFi",
)]
impl Plugin for MessageFetchTimer {
   async fn init() -> Result<(), String> {
      HOOKS.set(vec![
         intercept_requests(Hook::Sent.into(), &messages()),
         intercept_responses(Hook::Back.into(), &messages()),
      ]);
      let row = decorate(Hook::Row.into(), Decoration::ChannelEnd.name(), 0)
         .map_err(|err| err.name().to_owned())?;
      ROW.set(Some(row));
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _settings: Options) {
      redraw(None);
   }

   fn discord_request(_tag: Hook, request: Request, _body: &Body) -> RequestVerdict {
      if let Some(channel) = request.channel {
         STATE.with_borrow_mut(|state| {
            if !state.timed.contains_key(&channel) {
               state.started.entry(channel).or_insert_with(now);
            }
         });
      }
      RequestVerdict::Keep
   }

   async fn discord_rewrite_response(
      _tag: Hook,
      request: Request,
      status: u16,
      _body: &Body,
   ) -> Option<sunbird::plugin::discord::Response> {
      let channel = request.channel?;
      let at = now();
      STATE.with_borrow_mut(|state| {
         let started = state.started.remove(&channel)?;
         if (200..300).contains(&status) {
            state.timed.entry(channel).or_insert(at.saturating_sub(started));
         }
         Some(())
      })?;
      redraw(Some(channel));
      None
   }

   fn render(_tag: Hook, id: u64) -> Option<Rendered> {
      let options = Options::load();
      if !options.show_icon {
         return None;
      }
      let took = STATE.with_borrow(|state| state.timed.get(&id).copied())?;
      Some(Rendered {
         pieces: vec![Piece {
            text:  logic::took(took, options.show_ms)?,
            color: Some(logic::color(&options.icon_color).unwrap_or(GREEN)),
            icons: vec![Glyph {
               art:   GlyphArt::Svg(CLOCK.to_owned()),
               color: None,
               uri:   None,
            }],
         }],
         tint:   None,
      })
   }
}
