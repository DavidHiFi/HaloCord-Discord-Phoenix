//! Sort Friends (Vencord's SortFriendRequests): open friend requests, newest first.
//!
//! Sunbird has no way to change the order of Discord's own Pending list, so `/friendrequests`
//! opens a page with the same people in date order instead.

mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use logic::Request;
use sunbird::plugin::{
   commands::{
      Command,
      CommandShape,
      Invocation,
      Outcome,
      declare_command,
   },
   discord::get,
   json::Value,
   types::Place,
   ui::{
      Align,
      Component,
      Mounted,
      Node,
      Scroll,
      Space,
      Stack,
      Text,
      TextStyle,
      open_page,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showDates",
      title = "Show dates",
      description = "Show the day each friend request was sent",
      default = true
   )]
   dates: bool,
}

const PAGE: u32 = 1;
const STATIC: u32 = 2;

thread_local! {
   static COMMAND: RefCell<Option<Command>> = const { RefCell::new(None) };
   static OPEN: RefCell<Option<Mounted>> = const { RefCell::new(None) };
}

fn node(tag: u32, component: &Component) -> Result<Node, String> {
   Node::create(tag, component).map_err(|err| err.name().to_owned())
}

fn add_text(parent: &Node, value: String, style: TextStyle) -> Result<(), String> {
   let text = node(STATIC, &Component::Text(Text {
      value,
      style,
      color: None,
   }))?;
   parent.insert(&text, None);
   Ok(())
}

fn request(entry: &Value) -> Option<Request> {
   let user = entry.get("user")?;
   Some(Request {
      display: user.get("global_name").and_then(|name| name.text()),
      name:    user.get("username")?.text()?,
      since:   entry.get("since").and_then(|since| since.text()),
      spam:    entry.get("is_spam_request").and_then(|spam| spam.boolean()).unwrap_or(false),
   })
}

/// The open requests of `kind` in `list`, newest first.
fn requests(list: &[Value], kind: u64) -> Vec<Request> {
   let mut found: Vec<Request> = list
      .iter()
      .filter(|entry| entry.get("type").and_then(|kind| kind.unsigned()) == Some(kind))
      .filter_map(request)
      .collect();
   logic::sort(&mut found);
   found
}

async fn show() -> Result<(), String> {
   let response = get("/users/@me/relationships".to_owned())
      .await
      .map_err(|err| err.name().to_owned())?;
   if !(200..300).contains(&response.status) {
      return Err(format!("Discord answered {}", response.status));
   }
   let list = Value::parse(&response.body).ok_or("Discord's answer was not readable")?.items();
   let dates = Options::load().dates;
   let root = node(PAGE, &Component::Column(Stack {
      gap:   Space::Md,
      align: Align::Stretch,
      wrap:  false,
   }))?;
   let scroll = node(STATIC, &Component::Scroll(Scroll {
      max_height: None,
      columns:    1,
   }))?;
   for (title, kind) in [("Received", logic::INCOMING), ("Sent", logic::OUTGOING)] {
      let found = requests(&list, kind);
      add_text(&scroll, format!("{title} ({})", found.len()), TextStyle::Heading)?;
      if found.is_empty() {
         add_text(&scroll, "None open.".to_owned(), TextStyle::Muted)?;
      }
      for each in &found {
         add_text(&scroll, logic::line(each, dates), TextStyle::Body)?;
      }
   }
   root.insert(&scroll, None);
   let mounted = open_page("Friend Requests", &root).map_err(|err| err.name().to_owned())?;
   OPEN.set(Some(mounted));
   Ok(())
}

struct SortFriends;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_read],
   enabled: false,
   description: "Sort Friends: /friendrequests lists your open friend requests, newest first",
   version: "0.1.0",
   author: "HaloCord (from Vencord's SortFriendRequests)",
)]
impl Plugin for SortFriends {
   async fn init() -> Result<(), String> {
      let command = declare_command(
         0,
         "friendrequests",
         "Lists your open friend requests, newest first",
         None,
         &CommandShape::Options(Vec::new()),
      )
      .map_err(|err| format!("/friendrequests: {err:?}"))?;
      COMMAND.set(Some(command));
      Ok(())
   }

   async fn invoked(_tag: u32, _invocation: Invocation, _place: Place) -> Outcome {
      match show().await {
         Ok(()) => Outcome::None,
         Err(err) => Outcome::Reply(format!("Could not list your friend requests: {err}")),
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag == PAGE && matches!(event, Event::Dismissed) {
         OPEN.set(None);
      }
   }
}
