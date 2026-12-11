use std::cell::RefCell;

use hcs_logic::Separator;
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
enum Join {
   #[choice(value = "newline", label = "One per line")]
   NewLine,
   #[choice(value = "space", label = "Spaces between")]
   Space,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "label",
      title = "Menu row label",
      description = "The text of the row on a message's menu",
      default = "Copy Media Link"
   )]
   label:   String,
   #[setting(
      key = "proxy",
      title = "Use Discord's media proxy links",
      description = "Copy media.discordapp.net links in place of the original file links",
      default = false
   )]
   proxy:   bool,
   #[setting(
      key = "embeds",
      title = "Include embedded pictures and videos",
      description = "Also copy pictures and videos from link previews, not only uploads",
      default = true
   )]
   embeds:  bool,
   #[setting(
      key = "join",
      title = "Several links",
      description = "How links are joined when a message has more than one",
      default = Join::NewLine
   )]
   join:    Join,
   #[setting(
      key = "toast",
      title = "Say when copied",
      description = "Show a short note with how many links were copied",
      default = true
   )]
   toast:   bool,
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

fn links(message: &Message, options: &Options) -> Vec<String> {
   let mut links = Vec::new();
   for attachment in message.attachments() {
      let link = if options.proxy {
         attachment.proxy_url().or_else(|| attachment.url())
      } else {
         attachment.url().or_else(|| attachment.proxy_url())
      };
      links.extend(link);
   }
   if options.embeds {
      for embed in message.embeds() {
         for media in [embed.image(), embed.video(), embed.thumbnail()].into_iter().flatten() {
            let link = if options.proxy {
               media.proxy_url().or_else(|| media.url())
            } else {
               media.url().or_else(|| media.proxy_url())
            };
            links.extend(link);
         }
      }
   }
   links
}

struct CopyMediaLink;

#[sunbird_sdk::plugin(
   name: "Copy Media Link",
   platform: "desktop",
   settings: Options,
   grants: [],
   description: "Adds Copy Media Link to messages with pictures, videos or files",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for CopyMediaLink {
   async fn init() -> Result<(), String> {
      add_row(Options::load().label)
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::Label) {
         let _ = add_row(settings.label);
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      !links(message, &Options::load()).is_empty()
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let options = Options::load();
      let found = links(message, &options);
      let separator = match options.join {
         Join::NewLine => Separator::NewLine,
         Join::Space => Separator::Space,
      };
      let count = found.len();
      match hcs_logic::join_links(found, separator) {
         Some(text) => {
            copy(&text);
            if options.toast {
               toast(&if count == 1 {
                  "Media link copied".to_owned()
               } else {
                  format!("{count} media links copied")
               });
            }
         },
         None => toast("This message has no media links"),
      }
   }
}
