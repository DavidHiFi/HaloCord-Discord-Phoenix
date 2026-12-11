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
   #[setting(
      key = "showMs",
      title = "Show the time",
      description = "Write how long the messages took to load",
      default = true
   )]
   show_time: bool,
   #[setting(
      key = "inMs",
      title = "In milliseconds",
      description = "Write 850ms rather than 0.85s",
      default = true
   )]
   in_ms:     bool,
   #[setting(
      key = "showIcon",
      title = "Show icon",
      description = "Draw a small clock before the time",
      default = true
   )]
   icon:      bool,
   #[setting(
      key = "iconColor",
      title = "Icon colour",
      description = "Hex colour of the clock, like #00d166",
      default = "#00d166"
   )]
   color:     String,
   #[setting(
      key = "colorText",
      title = "Colour the time too",
      description = "Draw the time in the icon's colour rather than Discord's",
      default = false
   )]
   color_text: bool,
   #[setting(
      key = "firstPageOnly",
      title = "Only when opening a channel",
      description = "Time the first load of a channel, not older messages loaded while scrolling up",
      default = true
   )]
   first_only: bool,
   #[setting(
      key = "hideAfter",
      title = "Hide after (seconds)",
      description = "Take the time away this many seconds after the load. 0 keeps it until the next load",
      default = 0.0
   )]
   hide_after: f64,
}

const GREEN: u32 = 0xFF00_D166;
const CLOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill-rule="evenodd" d="M12 2a10 10 0 1 0 0 20a10 10 0 1 0 0-20zm-1 5h2v5.4l3.6 2.1l-1 1.7L11 13.6z"/></svg>"#;

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Row,
   Sent,
   Back,
}

/// One timed load: how long it took and when it finished, both in ms.
#[derive(Clone, Copy)]
struct Timed {
   took: u64,
   at:   u64,
}

#[derive(Default)]
struct State {
   /// When each channel's messages request went out.
   started: HashMap<u64, u64>,
   /// The last timed load per channel.
   timed:   HashMap<u64, Timed>,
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
   name: "Message Load Timer",
   settings: Options,
   tags: Hook,
   grants: [discord_write],
   description: "Shows how long a channel's messages took to load, beside the channel's name. Only watches; it never changes or sends a request",
   version: "0.1.0",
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
      if let Some(channel) = request.channel
         && (!Options::load().first_only || logic::first_page(&request.query))
      {
         STATE.with_borrow_mut(|state| state.started.insert(channel, now()));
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
            state.timed.insert(channel, Timed {
               took: at.saturating_sub(started),
               at,
            });
         }
         Some(())
      })?;
      redraw(Some(channel));
      None
   }

   fn render(_tag: Hook, id: u64) -> Option<Rendered> {
      let timed = STATE.with_borrow(|state| state.timed.get(&id).copied())?;
      let options = Options::load();
      if options.hide_after > 0.0 && now().saturating_sub(timed.at) as f64 > options.hide_after * 1000.0 {
         return None;
      }
      let color = logic::color(&options.color).unwrap_or(GREEN);
      let text = if options.show_time { logic::took(timed.took, options.in_ms)? } else { String::new() };
      let icons = if options.icon {
         vec![Glyph {
            art:   GlyphArt::Svg(CLOCK.to_owned()),
            color: Some(color),
            uri:   None,
         }]
      } else {
         Vec::new()
      };
      if text.is_empty() && icons.is_empty() {
         return None;
      }
      Some(Rendered {
         pieces: vec![Piece {
            text,
            color: options.color_text.then_some(color),
            icons,
         }],
         tint:   None,
      })
   }
}
