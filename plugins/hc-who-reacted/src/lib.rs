mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
   discord::get,
   entities::Message,
   host::sleep,
   json::Value,
   types::Place,
   ui::{
      Action,
      Align,
      Button,
      ButtonStyle,
      Choice,
      Component,
      Image,
      MessageAction,
      Mounted,
      Node,
      Space,
      Stack,
      Text,
      TextStyle,
      UiError,
      add_message_action,
      copy,
      open_page,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "menuLabel",
      title = "Menu row label",
      description = "The text of the row on a message's menu",
      default = "Who Reacted"
   )]
   menu_label: String,
   #[setting(
      key = "maxGroups",
      title = "Emoji listed",
      description = "How many of a message's reactions are read, from 1 to 25",
      default = 10.0
   )]
   max_groups: f64,
   #[setting(
      key = "maxUsers",
      title = "People per emoji",
      description = "How many of each emoji's reactors are listed, from 1 to 100",
      default = 25.0
   )]
   max_users:  f64,
   #[setting(key = "includeBots", title = "Include bots", description = "List bots that reacted too", default = true)]
   bots:       bool,
   #[setting(key = "showCount", title = "Show counts", description = "The number beside each emoji", default = true)]
   counts:     bool,
   #[setting(key = "avatars", title = "Show pictures", description = "Each person's picture beside their name", default = true)]
   avatars:    bool,
   #[setting(
      key = "copyButtons",
      title = "Copy buttons",
      description = "Buttons on the page that copy a mention, an ID or every name of an emoji's reactors",
      default = true
   )]
   copy_buttons: bool,
   #[setting(key = "toast", title = "Say when copied", description = "A short note after a copy", default = true)]
   toast:      bool,
}

const ROW: u32 = 1;
const PAGE: u32 = 2;
/// Tags from here up are the page's buttons, three for each emoji in order.
const COPY: u32 = 100;
const MOST_EMOJI: f64 = 25.0;
const AVATAR: u32 = 32;

/// One of a message's reactions, as its raw JSON has it.
struct Reaction {
   name:  String,
   id:    Option<String>,
   total: u64,
}

/// Someone who reacted, as Discord's list has them.
struct Person {
   id:     u64,
   name:   String,
   avatar: Option<String>,
}

#[derive(Default)]
struct State {
   row:    Option<Action>,
   page:   Option<Mounted>,
   /// The text behind each button on the open page, three a emoji.
   copies: Vec<String>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn ui(err: UiError) -> String {
   err.name().to_owned()
}

fn node(tag: u32, component: &Component) -> Result<Node, String> {
   Node::create(tag, component).map_err(ui)
}

fn words(value: String, style: TextStyle) -> Component {
   Component::Text(Text { value, style, color: None })
}

/// The reactions on a message's raw JSON, in Discord's order, counting super reactions.
fn reactions(json: &Value) -> Vec<Reaction> {
   json.get("reactions")
      .map(|list| list.items())
      .unwrap_or_default()
      .iter()
      .filter_map(|entry| {
         let emoji = entry.get("emoji")?;
         let name = emoji.get("name").and_then(|name| name.text())?;
         if name.is_empty() {
            return None;
         }
         let id = emoji.get("id").and_then(|id| id.text()).filter(|id| !id.is_empty());
         let total = entry
            .get("count_details")
            .map_or_else(
               || entry.get("count").and_then(|count| count.unsigned()),
               |details| {
                  let part = |key: &str| details.get(key).and_then(|count| count.unsigned()).unwrap_or(0);
                  Some(part("normal") + part("burst"))
               },
            )
            .unwrap_or(0);
         Some(Reaction { name, id, total })
      })
      .collect()
}

fn add_row(label: &str) {
   STATE.with_borrow_mut(|state| state.row = None);
   let action = add_message_action(ROW, &MessageAction {
      row:         Choice {
         label: label.to_owned(),
         icon: None,
         danger: false,
      },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   });
   if let Ok(action) = action {
      STATE.with_borrow_mut(|state| state.row = Some(action));
   }
}

/// `path` read from Discord, waiting out a "slow down" answer once.
async fn read(path: &str) -> Result<Value, String> {
   let response = get(path.to_owned()).await.map_err(|err| err.name().to_owned())?;
   if response.status == 429 {
      sleep(logic::retry_after_ms(&response.body)).await;
      let again = get(path.to_owned()).await.map_err(|err| err.name().to_owned())?;
      if again.status != 200 {
         return Err(format!("Discord answered {}", again.status));
      }
      return Value::parse(&again.body).ok_or_else(|| "the list was not readable".to_owned());
   }
   if response.status != 200 {
      return Err(format!("Discord answered {}", response.status));
   }
   Value::parse(&response.body).ok_or_else(|| "the list was not readable".to_owned())
}

/// The people who reacted with `reaction`, read from Discord.
async fn reactors(
   channel: u64,
   message: u64,
   reaction: &Reaction,
   most: u32,
   bots: bool,
) -> Result<Vec<Person>, String> {
   let path = format!(
      "/channels/{channel}/messages/{message}/reactions/{}?limit={most}",
      logic::emoji_path(&reaction.name, reaction.id.as_deref())
   );
   let list = read(&path).await?;
   Ok(list
      .items()
      .iter()
      .filter_map(|user| {
         let username = user.get("username")?.text()?;
         let display = user.get("global_name").and_then(|name| name.text());
         let bot = user.get("bot").and_then(|bot| bot.boolean()).unwrap_or(false);
         if bot && !bots {
            return None;
         }
         Some(Person {
            id:     user.get("id").and_then(|id| id.unsigned())?,
            name:   logic::person_name(&username, display.as_deref(), bot),
            avatar: user.get("avatar").and_then(|hash| hash.text()),
         })
      })
      .collect())
}

fn button(tag: u32, label: &str, enabled: bool) -> Result<Node, String> {
   let button = Button {
      label:    label.to_owned(),
      icon:     None,
      style:    ButtonStyle::Ghost,
      active:   false,
      disabled: !enabled,
   };
   node(tag, &Component::Button(button))
}

/// The page listing who reacted, and the text behind each button.
async fn page(channel: u64, message: u64, list: &[Reaction], options: &Options) -> Result<(Node, Vec<String>), String> {
   let root = node(PAGE, &Component::Column(Stack { gap: Space::Md, align: Align::Stretch, wrap: false }))?;
   if list.is_empty() {
      root.insert(&node(PAGE, &words("No reactions on this message".to_owned(), TextStyle::Muted))?, None);
      return Ok((root, Vec::new()));
   }
   let most = logic::page_limit(options.max_users);
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 1..=25")]
   let groups = options.max_groups.clamp(1.0, MOST_EMOJI) as usize;
   let mut copies = Vec::new();
   for reaction in list.iter().take(groups) {
      let block = node(PAGE, &Component::Column(Stack { gap: Space::Xs, align: Align::Stretch, wrap: false }))?;
      let header = node(PAGE, &Component::Row(Stack { gap: Space::Sm, align: Align::Center, wrap: true }))?;
      match reactors(channel, message, reaction, most, options.bots).await {
         Ok(people) => {
            let label = logic::emoji_label(&reaction.name, reaction.id.as_deref());
            let title = if options.counts {
               logic::heading(&label, reaction.total, people.len())
            } else {
               label
            };
            header.insert(&node(PAGE, &words(title, TextStyle::Label))?, None);
            if options.copy_buttons {
               let base = COPY + u32::try_from(copies.len()).unwrap_or(u32::MAX - COPY);
               let names: Vec<String> = people.iter().map(|person| person.name.clone()).collect();
               let mentions: Vec<String> = people.iter().map(|person| format!("<@{}>", person.id)).collect();
               let ids: Vec<String> = people.iter().map(|person| person.id.to_string()).collect();
               for (step, (label, list)) in
                  [("Names", names), ("Mentions", mentions), ("IDs", ids)].into_iter().enumerate()
               {
                  let tag = base + u32::try_from(step).unwrap_or(0);
                  header.insert(&button(tag, label, !list.is_empty())?, None);
                  copies.push(logic::copy_list(&list));
               }
            }
            block.insert(&header, None);
            if people.is_empty() {
               block.insert(&node(PAGE, &words("No one listed".to_owned(), TextStyle::Muted))?, None);
            }
            for person in people {
               let line = node(PAGE, &Component::Row(Stack { gap: Space::Sm, align: Align::Center, wrap: false }))?;
               if options.avatars {
                  let picture = Image {
                     url:    logic::avatar_url(person.id, person.avatar.as_deref(), AVATAR),
                     width:  AVATAR,
                     height: AVATAR,
                  };
                  line.insert(&node(PAGE, &Component::Image(picture))?, None);
               }
               line.insert(&node(PAGE, &words(person.name, TextStyle::Body))?, None);
               block.insert(&line, None);
            }
         },
         Err(err) => {
            block.insert(&header, None);
            block.insert(&node(PAGE, &words(format!("Could not read: {err}"), TextStyle::Muted))?, None);
         },
      }
      root.insert(&block, None);
   }
   Ok((root, copies))
}

async fn show(channel: u64, message: u64, list: Vec<Reaction>) {
   let options = Options::load();
   let (root, copies) = match page(channel, message, &list, &options).await {
      Ok(built) => built,
      Err(err) => {
         toast(&format!("Who reacted: {err}"));
         return;
      },
   };
   match open_page("Who Reacted", &root) {
      Ok(mounted) => {
         STATE.with_borrow_mut(|state| {
            state.page = Some(mounted);
            state.copies = copies;
         });
      },
      Err(err) => toast(&format!("Who reacted: {}", err.name())),
   }
}

struct WhoReacted;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_read],
   description: "Lists who reacted to a message, from a row in its menu",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for WhoReacted {
   async fn init() -> Result<(), String> {
      add_row(&Options::load().menu_label);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::MenuLabel) {
         add_row(&settings.menu_label);
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      message.json().get("reactions").is_some_and(|list| !list.items().is_empty())
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let (Some(channel), Some(id)) = (message.channel(), message.id()) else {
         toast("This message has no channel");
         return;
      };
      let list = reactions(&message.json());
      show(channel, id, list).await;
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      match (tag, event) {
         (PAGE, Event::Dismissed) => {
            STATE.with_borrow_mut(|state| {
               state.page = None;
               state.copies.clear();
            });
         },
         (tag, Event::Press) if tag >= COPY => {
            let text = STATE.with_borrow(|state| state.copies.get((tag - COPY) as usize).cloned());
            if let Some(text) = text {
               copy(&text);
               if Options::load().toast {
                  toast("Copied");
               }
            }
         },
         _ => {},
      }
   }
}
