mod logic;

use std::cell::RefCell;

use hcs_logic::Separator;
use logic::standalone_link;
use sunbird::plugin::{
   entities::Message,
   ui::{
      Action,
      Choice,
      MessageAction,
      add_message_action,
      choose,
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

const MEDIA: u32 = 0;
const LINK: u32 = 1;
const PICK: u32 = 2;

thread_local! {
   static PICK_ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
   static LINK_ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
}

fn add_media_row(label: String) -> Result<(), String> {
   ROW.set(None);
   ROW.set(Some(add_row(MEDIA, label)?));
   Ok(())
}

fn add_row(tag: u32, label: String) -> Result<Action, String> {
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
   add_message_action(tag, &row).map_err(|err| format!("message row: {}", err.name()))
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
   platform: "desktop",
   settings: Options,
   grants: [],
   description: "Copies media links and standalone web links from messages",
   version: "0.1.1",
   author: "DavidHiFi",
)]
impl Plugin for CopyMediaLink {
   async fn init() -> Result<(), String> {
      PICK_ROW.set(Some(add_row(PICK, "Copy One Media Link".to_owned())?));
      let link_row = add_row(LINK, "Copy Link".to_owned())?;
      add_media_row(Options::load().label)?;
      LINK_ROW.set(Some(link_row));
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::Label) {
         let _ = add_media_row(settings.label);
      }
   }

   fn action_visible(tag: u32, message: &Message) -> bool {
      match tag {
         PICK => links(message, &Options::load()).len() > 1,
         MEDIA => !links(message, &Options::load()).is_empty(),
         LINK => message.content().as_deref().and_then(standalone_link).is_some(),
         _ => false,
      }
   }

   async fn message_action(tag: u32, _child: Option<u32>, message: &Message) {
      let options = Options::load();
      if tag == LINK {
         if let Some(url) = message.content().as_deref().and_then(standalone_link) {
            copy(url);
            if options.toast {
               toast("Link copied!");
            }
         }
         return;
      }
      if tag == PICK {
         let found = links(message, &options);
         let rows = found.iter().enumerate().map(|(index, link)| Choice {
            label: format!("{}. {}", index + 1, logic::file_label(link)),
            icon: None,
            danger: false,
         }).collect();
         if let Some(index) = choose(Some("Copy one media link".to_owned()), None, rows).await
            && let Some(url) = found.get(index as usize)
         {
            copy(url);
            if options.toast {
               toast("Media link copied!");
            }
         }
         return;
      }
      if tag != MEDIA {
         return;
      }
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
                  "Media link copied!".to_owned()
               } else {
                  format!("{count} media links copied")
               });
            }
         },
         None => toast("This message has no media links"),
      }
   }
}
