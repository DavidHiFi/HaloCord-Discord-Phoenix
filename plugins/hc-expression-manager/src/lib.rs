mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use logic::Emoji;
use sunbird::plugin::{
   discord::get,
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   entities::Message,
   http::{
      Method,
      Request,
      fetch,
   },
   json::Value,
   log::{
      Level,
      write,
   },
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

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "rowLabel",
      title = "Menu row label",
      description = "The text of the row on a message's menu",
      default = "Clone Emoji"
   )]
   label:         String,
   #[setting(
      key = "namePrefix",
      title = "Name prefix",
      description = "Put this in front of every cloned emoji's name. Letters, digits and _ only",
      default = ""
   )]
   prefix:        String,
   #[setting(
      key = "keepAnimated",
      title = "Keep animated emojis moving",
      description = "Off uploads a still picture of animated emojis",
      default = true
   )]
   keep_animated: bool,
   #[setting(
      key = "imageSize",
      title = "Picture size (px)",
      description = "Discord shows emojis at 48px; bigger pictures may go over the 256 KB limit",
      default = 128.0
   )]
   size:          f64,
   #[setting(
      key = "copyRow",
      title = "Also offer Copy Emoji Link",
      description = "Adds a row that copies the emoji's picture link, no server needed",
      default = true
   )]
   copy_row:      bool,
}

const CLONE: u32 = 1;
const LINK: u32 = 2;

thread_local! {
   static ROWS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
   static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn row(tag: u32, label: String) -> Option<Action> {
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
   add_message_action(tag, &row)
      .inspect_err(|err| write(Level::Warn, &format!("hc-expression-manager: row: {}", err.name())))
      .ok()
}

fn sync(options: &Options) {
   ROWS.set(Vec::new());
   let mut rows: Vec<Action> = row(CLONE, options.label.clone()).into_iter().collect();
   if options.copy_row {
      rows.extend(row(LINK, "Copy Emoji Link".to_owned()));
   }
   ROWS.set(rows);
}

fn size(options: &Options) -> u32 {
   logic::image_size(options.size)
}

async fn pick_emoji(found: &[Emoji], title: &str, all: bool) -> Option<Vec<Emoji>> {
   if found.len() == 1 {
      return Some(found.to_vec());
   }
   let mut rows: Vec<Choice> = found
      .iter()
      .map(|emoji| Choice {
         label:  format!(":{}:", emoji.name),
         icon:   None,
         danger: false,
      })
      .collect();
   if all {
      rows.push(Choice {
         label:  format!("All {}", found.len()),
         icon:   None,
         danger: false,
      });
   }
   let at = choose(Some(title.to_owned()), None, rows).await? as usize;
   if at < found.len() { Some(vec![found[at].clone()]) } else { Some(found.to_vec()) }
}

/// Servers where you may add emojis, as (id, name).
async fn servers() -> Result<Vec<(String, String)>, String> {
   let reply = get("/users/@me/guilds".to_owned()).await.map_err(|err| format!("servers: {}", err.name()))?;
   if reply.status != 200 {
      return Err(format!("servers: status {}", reply.status));
   }
   let json = Value::parse(&reply.body).ok_or("servers: bad reply")?;
   let mut out: Vec<(String, String)> = json
      .items()
      .iter()
      .filter(|guild| {
         let owner = guild.get("owner").and_then(|value| value.boolean()).unwrap_or(false);
         let permissions = guild
            .get("permissions")
            .and_then(|value| {
               value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
            })
            .unwrap_or(0);
         logic::can_add(owner, permissions)
      })
      .filter_map(|guild| {
         let id = guild.get("id")?.text()?;
         let name = guild.get("name").and_then(|value| value.text()).unwrap_or_else(|| id.clone());
         Some((id, name))
      })
      .collect();
   out.sort_by_key(|(_, name)| name.to_lowercase());
   Ok(out)
}

async fn upload(guild: &str, emoji: &Emoji, options: &Options) -> Result<(), String> {
   let animated = emoji.animated && options.keep_animated;
   let picture = fetch(Request {
      method:  Method::Get,
      url:     emoji.url(options.keep_animated, size(options)),
      headers: Vec::new(),
      body:    None,
   })
   .await
   .map_err(|err| format!("picture: {err:?}"))?;
   if picture.status != 200 {
      return Err(format!("couldn't get the picture (status {})", picture.status));
   }
   let name = logic::upload_name(&options.prefix, &emoji.name);
   let reply = send(Write {
      method: WriteMethod::Post,
      path:   format!("/guilds/{guild}/emojis"),
      body:   Some(logic::create_body(&name, animated, &picture.body)),
   })
   .await
   .map_err(|err| format!("upload: {}", err.name()))?;
   if reply.status >= 300 {
      let code = Value::parse(&reply.body)
         .and_then(|json| json.get("code"))
         .and_then(|code| code.integer());
      return Err(logic::failure(reply.status, code));
   }
   Ok(())
}

async fn clone(message: &Message) {
   let options = Options::load();
   let found = logic::emojis(&message.content().unwrap_or_default());
   let Some(chosen) = pick_emoji(&found, "Which emoji?", true).await else { return };
   let list = match servers().await {
      Ok(list) => list,
      Err(err) => {
         write(Level::Warn, &format!("hc-expression-manager: {err}"));
         toast("Couldn't load your servers");
         return;
      },
   };
   if list.is_empty() {
      toast("You can't add emojis to any of your servers");
      return;
   }
   let rows: Vec<Choice> = list
      .iter()
      .map(|(_, name)| Choice {
         label:  name.clone(),
         icon:   None,
         danger: false,
      })
      .collect();
   let Some(at) = choose(Some("Clone to which server?".to_owned()), None, rows).await else { return };
   let Some((guild, guild_name)) = list.get(at as usize) else { return };
   let mut added = 0;
   let mut last_error = None;
   for emoji in &chosen {
      match upload(guild, emoji, &options).await {
         Ok(()) => added += 1,
         Err(err) => {
            write(Level::Warn, &format!("hc-expression-manager: :{}: {err}", emoji.name));
            last_error = Some(err);
         },
      }
   }
   match (added, last_error) {
      (_, None) => toast(&format!("Added {} to {guild_name}", logic::plural(added, "emoji"))),
      (0, Some(err)) => toast(&format!("Couldn't add it: {err}")),
      (_, Some(err)) => toast(&format!("Added {added} of {}, then: {err}", chosen.len())),
   }
}

struct ExpressionManager;

#[sunbird_sdk::plugin(
   name: "Clone Emoji",
   platform: "desktop",
   settings: Options,
   grants: [discord_read, discord_write, http],
   description: "Adds Clone Emoji to messages with custom emojis, copying them into a server you manage. Also copies an emoji's picture link",
   warning: "Adds emojis to servers you pick. Nothing happens until you choose a server",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for ExpressionManager {
   async fn init() -> Result<(), String> {
      sync(&Options::load());
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::Label | OptionsKey::CopyRow) {
         sync(&options);
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      !logic::emojis(&message.content().unwrap_or_default()).is_empty()
   }

   async fn message_action(tag: u32, _child: Option<u32>, message: &Message) {
      if tag == LINK {
         let options = Options::load();
         let found = logic::emojis(&message.content().unwrap_or_default());
         if let Some(chosen) = pick_emoji(&found, "Copy which link?", false).await
            && let Some(emoji) = chosen.first()
         {
            copy(&emoji.url(options.keep_animated, size(&options)));
            toast(&format!("Copied the link for :{}:", emoji.name));
         }
         return;
      }
      if BUSY.replace(true) {
         toast("Already cloning, one moment");
         return;
      }
      clone(message).await;
      BUSY.set(false);
   }
}
