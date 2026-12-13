//! Full Search Context: the menu on a message search result gets the rows
//! plugins add to the message menu, and a few of its own.

mod logic;

use std::cell::RefCell;

use sunbird::plugin::{
   entities::Message,
   stores::{
      Cell,
      sql,
   },
   tweaks::{
      Held,
      take,
   },
   ui::{
      Action,
      Choice,
      MessageAction,
      add_search_action,
      copy,
      navigate,
      open_url,
      toast,
   },
};
use sunbird_sdk::Tweak;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "pluginRows",
      title = "Options from other plugins",
      description = "Show what your plugins add to a message's menu on search results too",
      default = true
   )]
   plugin_rows: bool,
}

const COPY_TEXT: u32 = 0;
const JUMP: u32 = 1;
const OPEN_IMAGE: u32 = 2;

#[derive(Default)]
struct State {
   rows:  Vec<Action>,
   shown: Option<Held>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn row(tag: u32, label: &str) -> Result<Action, String> {
   let row = MessageAction {
      row:         Choice {
         label:  label.to_owned(),
         icon:   None,
         danger: false,
      },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   };
   add_search_action(tag, &row).map_err(|err| format!("search result row: {}", err.name()))
}

/// Shows the rows of other plugins, or stops.
fn show_plugin_rows(on: bool) -> Result<(), String> {
   let shown = if on {
      let held = take(Tweak::SearchMessageActions.name())
         .map_err(|err| format!("rows of other plugins: {}", err.name()))?;
      Some(held)
   } else {
      None
   };
   STATE.with_borrow_mut(|state| state.shown = shown);
   Ok(())
}

fn written(message: &Message) -> Option<String> {
   message.content().filter(|text| !text.trim().is_empty())
}

/// The first picture uploaded with `message` or shown by one of its links.
fn picture(message: &Message) -> Option<String> {
   message
      .attachments()
      .iter()
      .filter(|file| {
         logic::is_picture(file.content_type().as_deref(), file.filename().as_deref())
      })
      .find_map(|file| file.url())
      .or_else(|| {
         message
            .embeds()
            .iter()
            .find_map(|embed| {
               let image = embed.image()?;
               image.proxy_url().or_else(|| image.url())
            })
      })
}

/// The server `channel` is in, `Some(None)` for a DM. A search result does
/// not always name it.
async fn server(channel: u64) -> Option<Option<u64>> {
   let query = "SELECT CAST(k AS TEXT) FROM channels WHERE k LIKE ? LIMIT 1";
   let rows = sql(query.to_owned(), vec![format!("%:{channel:020}")]).await.ok()?;
   match rows.rows.first()?.first()? {
      Cell::Text(key) => logic::server(key),
      _ => None,
   }
}

async fn jump(message: &Message) -> Result<(), String> {
   let (Some(id), Some(channel)) = (message.id(), message.channel()) else {
      return Err("Discord did not say where this message is".to_owned());
   };
   let server = match message.guild() {
      Some(guild) => Some(guild),
      None => {
         server(channel)
            .await
            .ok_or("Discord has not loaded this message's channel")?
      },
   };
   navigate(server, channel, Some(id)).map_err(|err| format!("could not jump there ({})", err.name()))
}

struct FullSearchContext;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Right-click a search result to get your plugins' message options, plus Copy Text",
   version: "0.1.0",
   author: "HaloCord (from Equicord's FullSearchContext)",
   enabled: false,
)]
impl Plugin for FullSearchContext {
   async fn init() -> Result<(), String> {
      let rows = vec![
         row(COPY_TEXT, "Copy Text")?,
         row(JUMP, "Jump to Message")?,
         row(OPEN_IMAGE, "Open Image in Browser")?,
      ];
      STATE.with_borrow_mut(|state| state.rows = rows);
      show_plugin_rows(Options::load().plugin_rows)
   }

   async fn setting_changed(_key: OptionsKey, settings: Options) {
      if let Err(problem) = show_plugin_rows(settings.plugin_rows) {
         toast(&format!("Full Search Context: {problem}."));
      }
   }

   fn action_visible(tag: u32, message: &Message) -> bool {
      match tag {
         COPY_TEXT => written(message).is_some(),
         OPEN_IMAGE => picture(message).is_some(),
         _ => true,
      }
   }

   async fn message_action(tag: u32, _child: Option<u32>, message: &Message) {
      match tag {
         COPY_TEXT => {
            if let Some(text) = written(message) {
               copy(&text);
               toast("Text copied");
            }
         },
         OPEN_IMAGE => {
            if let Some(url) = picture(message)
               && open_url(&url).is_err()
            {
               toast("Full Search Context: the picture could not be opened.");
            }
         },
         _ => {
            if let Err(problem) = jump(message).await {
               toast(&format!("Full Search Context: {problem}."));
            }
         },
      }
   }
}
