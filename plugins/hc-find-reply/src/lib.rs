mod logic;

use std::{
   cell::RefCell,
   collections::HashSet,
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use logic::{
   Later,
   Rules,
};
use sunbird::plugin::{
   discord::{
      Interceptor,
      Method,
      Request,
      Route,
      get,
      observe,
   },
   entities::{
      Body,
      Message,
   },
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::sleep,
   json::Value,
   log::{
      Level,
      write,
   },
   types::Place,
   ui::{
      Action,
      Align,
      Button,
      ButtonStyle,
      Choice,
      Component,
      Dialog,
      DialogSize,
      MessageAction,
      Mounted,
      Node,
      Space,
      Stack,
      UiError,
      add_message_action,
      navigate,
      open_dialog,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "includePings", title = "Count pings", description = "Messages that mention the author count as replies too", default = false)]
   include_pings:  bool,
   #[setting(key = "includeAuthor", title = "Count replies to the author", description = "Messages that reply to any message by this author count too", default = false)]
   include_author: bool,
   #[setting(key = "pages", title = "How far to look", description = "Pages of 100 later messages to search before giving up", default = 10.0)]
   pages:          f64,
   #[setting(key = "hideButtonIfNoReply", title = "Hide with no replies", description = "Hides the button if there are no replies to the message", default = true)]
   hide:           bool,
}

const ROW: u32 = 1;
const LOADED: u32 = 2;
const CREATED: u32 = 3;
const CLOSE: u32 = 4;
/// One button per reply, from here up.
const REPLIES: u32 = 100;

/// Enough for a long session; past it the oldest half goes by starting over.
const MAX_REPLIED: usize = 20_000;

/// The panel that steps between several replies.
struct Panel {
   _dialog: Mounted,
   guild:   Option<u64>,
   channel: u64,
   replies: Vec<u64>,
}

#[derive(Default)]
struct State {
   row:     Option<Action>,
   loaded:  Option<Interceptor>,
   created: Option<Subscription>,
   /// Messages something seen so far replies to, or whose author a later one answers.
   replied: HashSet<u64>,
   panel:   Option<Panel>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn replied(ids: impl IntoIterator<Item = u64>) {
   STATE.with_borrow_mut(|state| {
      if state.replied.len() > MAX_REPLIED {
         state.replied.clear();
      }
      state.replied.extend(ids);
   });
}

fn jump(guild: Option<u64>, channel: u64, reply: u64) {
   if let Err(err) = navigate(guild, channel, Some(reply)) {
      toast(&format!("Find Reply: could not jump there ({}).", err.name()));
   }
}

fn open_panel(guild: Option<u64>, channel: u64, replies: Vec<u64>) -> Result<(), UiError> {
   let root = Node::create(CLOSE, &Component::Row(Stack {
      gap:   Space::Sm,
      align: Align::Center,
      wrap:  true,
   }))?;
   for at in 0..u32::try_from(replies.len()).unwrap_or(0) {
      let button = Button {
         label:    format!("{}", at + 1),
         icon:     None,
         style:    ButtonStyle::Secondary,
         active:   false,
         disabled: false,
      };
      root.insert(&Node::create(REPLIES + at, &Component::Button(button))?, None);
   }
   let dialog = open_dialog(
      &Dialog {
         title:    "Replies".to_owned(),
         subtitle: Some(format!("{} replies, oldest first", replies.len())),
         size:     DialogSize::Small,
      },
      &root,
      None,
   )?;
   STATE.with_borrow_mut(|state| {
      state.panel = Some(Panel {
         _dialog: dialog,
         guild,
         channel,
         replies,
      });
   });
   Ok(())
}

fn snowflake(value: &Value) -> Option<u64> {
   value.unsigned().or_else(|| value.text()?.parse().ok())
}

fn id(value: &Value, key: &str) -> Option<u64> {
   value.get(key).as_ref().and_then(snowflake)
}

fn later(message: &Value) -> Option<Later> {
   Some(Later {
      id:       id(message, "id")?,
      author:   message.get("author").as_ref().and_then(|author| id(author, "id")).unwrap_or(0),
      replies:  message.get("message_reference").as_ref().and_then(|reference| id(reference, "message_id")),
      mentions: message
         .get("mentions")
         .map(|people| people.items().iter().filter_map(|person| id(person, "id")).collect())
         .unwrap_or_default(),
   })
}

fn retry_after_ms(body: &str) -> u32 {
   Value::parse(body)
      .and_then(|value| value.get("retry_after")?.number())
      .filter(|secs| secs.is_finite() && *secs >= 0.0)
      .map_or(1000, |secs| {
         #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped first")]
         let ms = (secs * 1000.0).clamp(0.0, 60_000.0) as u32;
         ms
      })
}

async fn page(path: &str) -> Result<Vec<Later>, String> {
   for attempt in 0..3 {
      let response = get(path.to_owned()).await.map_err(|err| format!("{err:?}"))?;
      match response.status {
         200..300 => {
            let items = Value::parse(&response.body).map(|value| value.items()).unwrap_or_default();
            return Ok(items.iter().filter_map(later).collect());
         },
         429 if attempt < 2 => sleep(retry_after_ms(&response.body)).await,
         403 => return Err("you can't read this channel's history".to_owned()),
         status => return Err(format!("Discord said {status}")),
      }
   }
   Err("Discord kept saying slow down".to_owned())
}

async fn find(channel: u64, target: u64, author: u64) -> Result<Vec<u64>, String> {
   let options = Options::load();
   let rules = Rules {
      pings:  options.include_pings,
      author: options.include_author,
   };
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped first")]
   let pages = options.pages.clamp(1.0, 100.0) as u32;
   let mut known: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
   known.insert(target, author);
   let mut after = target;
   for _ in 0..pages {
      let seen = page(&logic::page_path(channel, after)).await?;
      for each in &seen {
         known.insert(each.id, each.author);
      }
      let found = logic::replies(&seen, target, author, rules, &known);
      if !found.is_empty() {
         return Ok(found);
      }
      match logic::next_after(&seen) {
         Some(next) if seen.len() >= 100 => after = next,
         _ => break,
      }
   }
   Ok(Vec::new())
}

struct FindReply;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_read, gateway],
   description: "Adds a Jump to Reply row on messages that jumps to the first reply to it",
   version: "0.1.1",
   author: "DavidHiFi",
)]
impl Plugin for FindReply {
   async fn init() -> Result<(), String> {
      let row = add_message_action(ROW, &MessageAction {
         row:         Choice {
            label:  "Jump to Reply".to_owned(),
            icon:   None,
            danger: false,
         },
         priority:    0,
         conditional: true,
         children:    Vec::new(),
      })
      .inspect_err(|err| write(Level::Info, &format!("hc-find-reply: no message row: {}", err.name())))
      .ok();
      let loaded = observe(LOADED, &Route {
         method:   Some(Method::Get),
         endpoint: sunbird_sdk::Api::Messages.into(),
      });
      let created = subscribe(CREATED, "MESSAGE_CREATE", Filter {
         channel: None,
         guild:   None,
         author:  None,
      })
      .map_err(|err| err.name().to_owned())?;
      STATE.with_borrow_mut(|state| {
         state.row = row;
         state.loaded = Some(loaded);
         state.created = Some(created);
      });
      Ok(())
   }

   async fn discord_response(_tag: u32, _request: Request, status: u16, body: &Body) {
      if (200..300).contains(&status) {
         replied(body.messages().iter().filter_map(Message::reply_to));
      }
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      replied(payload.message().and_then(|message| message.reply_to()));
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      let options = Options::load();
      // Pings and replies to the author elsewhere aren't tracked, so those two keep the row.
      !options.hide
         || options.include_pings
         || options.include_author
         || message.id().is_some_and(|id| STATE.with_borrow(|state| state.replied.contains(&id)))
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      match event {
         UiEvent::Dismissed => STATE.with_borrow_mut(|state| state.panel = None),
         UiEvent::Press if tag >= REPLIES => {
            let at = STATE.with_borrow(|state| {
               let panel = state.panel.as_ref()?;
               let reply = *panel.replies.get((tag - REPLIES) as usize)?;
               Some((panel.guild, panel.channel, reply))
            });
            if let Some((guild, channel, reply)) = at {
               jump(guild, channel, reply);
            }
         },
         _ => {},
      }
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let (Some(channel), Some(target)) = (message.channel(), message.id()) else {
         return;
      };
      let author = message.author().and_then(|author| author.id()).unwrap_or(0);
      match find(channel, target, author).await {
         Ok(replies) => {
            let Some(first) = replies.first() else {
               toast("Couldn't find a reply.");
               return;
            };
            let guild = message.guild();
            jump(guild, channel, *first);
            if replies.len() > 1 {
               match open_panel(guild, channel, replies) {
                  Ok(()) => toast("Use the panel to navigate between replies."),
                  Err(err) => write(Level::Info, &format!("hc-find-reply: panel: {}", err.name())),
               }
            }
         },
         Err(err) => toast(&format!("Find Reply: {err}.")),
      }
   }
}
