mod logic;

use std::cell::RefCell;

use hcs_logic::json;
use sunbird::plugin::{
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   entities::Message,
   json::Value,
   log::{
      Level,
      write,
   },
   rewrite::{
      enqueue,
      enqueue_update,
   },
   ui::{
      Action,
      Choice,
      MessageAction,
      add_message_action,
      toast,
   },
};
use sunbird_sdk::Event;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showRow",
      title = "Show previews row",
      description = "Add a row to the message menu that makes previews for links without one",
      default = true
   )]
   show_row: bool,
   #[setting(
      key = "hideRow",
      title = "Hide previews row",
      description = "Add a row to the message menu that hides a message's link previews",
      default = true
   )]
   hide_row: bool,
   #[setting(
      key = "maxLinks",
      title = "Most links per message",
      description = "Make previews for at most this many links in one message",
      default = 5.0
   )]
   most:     f64,
}

impl Options {
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped"
   )]
   fn most(&self) -> usize {
      if self.most.is_finite() { self.most.clamp(1.0, 10.0) as usize } else { 5 }
   }
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Show,
   Hide,
}

thread_local! {
   static ROWS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
}

fn row(hook: Hook, label: &str) -> Option<Action> {
   let action = MessageAction {
      row:         Choice { label: label.to_owned(), icon: None, danger: false },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   };
   add_message_action(hook.into(), &action)
      .map_err(|err| write(Level::Info, &format!("hc-show-message-embeds: no row ({})", err.name())))
      .ok()
}

fn place(options: &Options) {
   let mut rows = Vec::new();
   if options.show_row {
      rows.extend(row(Hook::Show, "Show link previews"));
   }
   if options.hide_row {
      rows.extend(row(Hook::Hide, "Hide link previews"));
   }
   ROWS.set(rows);
}

fn embed_urls(message: &Message) -> Vec<Option<String>> {
   message.embeds().iter().map(|embed| embed.url()).collect()
}

fn missing(message: &Message) -> Vec<String> {
   let content = message.content().unwrap_or_default();
   let embedded: Vec<String> = embed_urls(message).into_iter().flatten().collect();
   logic::missing(&content, &embedded, Options::load().most())
}

fn removable(message: &Message) -> Vec<u32> {
   logic::removable(&message.content().unwrap_or_default(), &embed_urls(message))
}

async fn show(message: &Message) {
   let links = missing(message);
   if links.is_empty() {
      toast("Every link here already has a preview.");
      return;
   }
   let body = json::object([("urls", json::array(links.iter().map(|link| json::string(link))))]);
   let sent = send(Write {
      method: WriteMethod::Post,
      path:   "/unfurler/embed-urls".to_owned(),
      body:   Some(body),
   })
   .await;
   let answer = match sent {
      Ok(response) if (200..300).contains(&response.status) => Value::parse(&response.body),
      Ok(response) => {
         toast(&format!("Discord would not make a preview (HTTP {}).", response.status));
         return;
      },
      Err(err) => {
         toast(&format!("Could not ask Discord for a preview ({}).", err.name()));
         return;
      },
   };
   let fresh = answer.and_then(|body| body.get("embeds")).map(|embeds| embeds.items()).unwrap_or_default();
   if fresh.is_empty() {
      toast("Discord found nothing to preview for these links.");
      return;
   }
   let copy = message.json();
   let old = copy.get("embeds").map(|embeds| embeds.items()).unwrap_or_default();
   let all = json::array(old.iter().chain(fresh.iter()).map(Value::to_text));
   if !copy.set("embeds", &all) {
      toast("Could not add the previews to this message.");
      return;
   }
   if let Err(err) = enqueue(Event::MessageUpdate.name(), &copy.to_text()) {
      toast(&format!("Could not show the previews ({}).", err.name()));
   }
}

fn hide(message: &Message) {
   let indices = removable(message);
   if indices.is_empty() {
      return;
   }
   let shown = message.detach().ok().filter(|copy| copy.remove_embeds(&indices).is_ok());
   let Some(copy) = shown else {
      toast("Could not hide the previews on this message.");
      return;
   };
   if let Err(err) = enqueue_update(&copy) {
      toast(&format!("Could not hide the previews ({}).", err.name()));
   }
}

struct ShowMessageEmbeds;

#[sunbird_sdk::plugin(
   tags: Hook,
   settings: Options,
   grants: [discord_write, rewrite],
   description: "Adds message menu rows that make previews for links without one, or hide them. Only you see the change",
   version: "0.1.0",
   author: "HaloCord (from Equicord's ShowMessageEmbeds by Suffocate)",
)]
impl Plugin for ShowMessageEmbeds {
   async fn init() -> Result<(), String> {
      place(&Options::load());
      Ok(())
   }

   fn action_visible(tag: Hook, message: &Message) -> bool {
      match tag {
         Hook::Show => !missing(message).is_empty(),
         Hook::Hide => !removable(message).is_empty(),
      }
   }

   async fn message_action(tag: Hook, _child: Option<u32>, message: &Message) {
      match tag {
         Hook::Show => show(message).await,
         Hook::Hide => hide(message),
      }
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      place(&options);
   }
}
