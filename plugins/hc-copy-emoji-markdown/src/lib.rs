mod logic;

use std::cell::RefCell;

use logic::{
   Emoji,
   Format,
};
use sunbird::plugin::{
   entities::Message,
   ui::{
      Action,
      Choice,
      MessageAction,
      add_message_action,
      copy,
      toast,
   },
};

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum CopyAs {
   #[choice(value = "markdown", label = "Emoji markdown, like <:name:id>")]
   Markdown,
   #[choice(value = "link", label = "A link to the picture")]
   Link,
   #[choice(value = "name", label = "The name, like :name:")]
   Name,
}

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum Between {
   #[choice(value = "space", label = "A space")]
   Space,
   #[choice(value = "line", label = "A new line")]
   Line,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "label",
      title = "Menu row label",
      description = "The text of the row on a message's menu",
      default = "Copy Emoji Markdown"
   )]
   label:     String,
   #[setting(
      key = "copyAs",
      title = "Copy as",
      description = "What to copy for each custom emoji",
      default = CopyAs::Markdown
   )]
   copy_as:   CopyAs,
   #[setting(
      key = "reactions",
      title = "Include reactions",
      description = "Also copy the custom emoji people reacted with",
      default = true
   )]
   reactions: bool,
   #[setting(
      key = "forwarded",
      title = "Include forwarded messages",
      description = "Also look in forwarded messages inside this one",
      default = true
   )]
   forwarded: bool,
   #[setting(
      key = "dedupe",
      title = "Copy each emoji once",
      description = "Leave out repeats of the same emoji",
      default = true
   )]
   dedupe:    bool,
   #[setting(
      key = "between",
      title = "Between emoji",
      description = "What goes between emoji when there are several",
      default = Between::Space
   )]
   between:   Between,
   #[setting(
      key = "size",
      title = "Picture size",
      description = "Pixels across for picture links, rounded up to 16, 32, 64 and so on to 4096",
      default = 64.0
   )]
   size:      f64,
   #[setting(
      key = "toast",
      title = "Say when copied",
      description = "Show a short note after the emoji are copied",
      default = true
   )]
   toast:     bool,
}

thread_local! {
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
}

fn add_row(label: String) -> Result<(), String> {
   ROW.set(None);
   let row = MessageAction {
      row:         Choice {
         label,
         icon: None,
         danger: false,
      },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   };
   let action = add_message_action(0, &row).map_err(|err| format!("message row: {}", err.name()))?;
   ROW.set(Some(action));
   Ok(())
}

fn reaction_emojis(message: &Message) -> Vec<Emoji> {
   let reactions = message.json().get("reactions").map(|list| list.items()).unwrap_or_default();
   reactions
      .into_iter()
      .filter_map(|reaction| {
         let emoji = reaction.get("emoji")?;
         let id = emoji.get("id")?.text()?.parse().ok()?;
         let name = emoji.get("name").and_then(|name| name.text()).unwrap_or_else(|| "emoji".to_owned());
         let animated = emoji.get("animated").and_then(|flag| flag.boolean()).unwrap_or(false);
         Some(Emoji { name, id, animated })
      })
      .collect()
}

fn gather(message: &Message, options: &Options) -> Vec<Emoji> {
   let mut found = logic::find_emojis(&message.content().unwrap_or_default());
   if options.forwarded {
      for inner in message.snapshots() {
         found.extend(logic::find_emojis(&inner.content().unwrap_or_default()));
      }
   }
   if options.reactions {
      found.extend(reaction_emojis(message));
   }
   if options.dedupe { logic::dedupe(found) } else { found }
}

const fn format(copy_as: CopyAs) -> Format {
   match copy_as {
      CopyAs::Markdown => Format::Markdown,
      CopyAs::Link => Format::Link,
      CopyAs::Name => Format::Name,
   }
}

struct CopyEmojiMarkdown;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [],
   description: "Adds Copy Emoji Markdown to messages with custom emoji",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for CopyEmojiMarkdown {
   async fn init() -> Result<(), String> {
      add_row(Options::load().label)
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::Label) {
         let _ = add_row(settings.label);
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      !gather(message, &Options::load()).is_empty()
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let options = Options::load();
      let list = gather(message, &options);
      let separator = match options.between {
         Between::Space => " ",
         Between::Line => "\n",
      };
      let size = logic::snap_size(options.size);
      match logic::render(&list, format(options.copy_as), size, separator) {
         Some(text) => {
            copy(&text);
            if options.toast {
               toast(&logic::toast_text(list.len()));
            }
         },
         None => toast("This message has no custom emoji"),
      }
   }
}
