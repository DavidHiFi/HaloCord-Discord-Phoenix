mod logic;

use std::cell::RefCell;

use logic::Candidate;
use sunbird::plugin::{
   discord::get,
   entities::Message,
   json::Value,
   ui::{Action, Choice, MessageAction, add_message_action, choose, navigate, toast},
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "includePings",
      title = "Include mentions",
      description = "Also find messages that mention the original author",
      default = true
   )]
   include_pings: bool,
   #[setting(
      key = "includeAuthor",
      title = "Include other replies to the author",
      description = "Also find replies to other messages by the original author",
      default = false
   )]
   include_author: bool,
   #[setting(key = "pages", title = "How far to look", description = "Search 1 to 10 batches of 100 messages", default = 10.0)]
   pages: f64,
   #[setting(key = "hideButtonIfNoReply", title = "Hide with no replies", description = "Hide the action after a search finds no replies for 30 seconds", default = true)]
   hide_empty: bool,
   #[setting(
      key = "chooseReply",
      title = "Choose between replies",
      description = "Show a picker when multiple replies are found",
      default = true
   )]
   choose_reply: bool,
}

thread_local! {
   static EMPTY: RefCell<Option<(u64, u64, u64)>> = const { RefCell::new(None) };
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
}

fn id(value: &Value, key: &str) -> Option<u64> {
   let value = value.get(key)?;
   value.unsigned().or_else(|| value.text()?.parse().ok())
}

fn author(value: &Value) -> Option<u64> {
   id(&value.get("author")?, "id")
}

async fn messages(channel: u64, target: u64) -> Result<Vec<Candidate>, String> {
   let path = format!("/channels/{channel}/messages?after={target}&limit=100");
   let response = get(path)
      .await
      .map_err(|err| format!("Could not read channel history ({err:?})."))?;
   if response.status != 200 {
      return Err(format!(
         "Could not read channel history (HTTP {}).",
         response.status
      ));
   }
   let page = Value::parse(&response.body).ok_or("Discord returned unreadable history.")?;
   Ok(page
      .items()
      .into_iter()
      .filter_map(|message| {
         let reply_to = message
            .get("message_reference")
            .and_then(|reference| id(&reference, "message_id"));
         Some(Candidate {
            id: id(&message, "id")?,
            author: author(&message),
            reply_to,
            referenced_author: message.get("referenced_message").as_ref().and_then(author),
            content: message
               .get("content")
               .and_then(|value| value.text())
               .unwrap_or_default(),
         })
      })
      .collect())
}

struct FindReply;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_read],
   description: "Find replies and jump to them from a message menu",
   version: "0.1.2",
   author: "HaloCord (from newwares)",
)]
impl Plugin for FindReply {
   async fn init() -> Result<(), String> {
      let row = add_message_action(
         0,
         &MessageAction {
            row: Choice {
               label: "Find Reply".into(),
               icon: None,
               danger: false,
            },
            priority: 0,
            conditional: true,
            children: Vec::new(),
         },
      )
      .map_err(|err| format!("Find Reply: {}", err.name()))?;
      ROW.set(Some(row));
      Ok(())
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      let (Some(id), Some(channel)) = (message.id(), message.channel()) else { return false };
      !Options::load().hide_empty || !EMPTY.with_borrow(|v| v.is_some_and(|(c, m, at)| c == channel && m == id && sunbird::plugin::host::now().saturating_sub(at) < 30_000))
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let (Some(target), Some(channel)) = (message.id(), message.channel()) else {
         return;
      };
      let original_author = message.author().and_then(|user| user.id());
      let guild = message.guild();
      let options = Options::load();
      let mut page = Vec::new();
      let mut cursor = target;
      for _ in 0..(options.pages as usize).clamp(1,10) {
         let batch = match messages(channel, cursor).await {
            Ok(batch) => batch,
            Err(error) => { toast(&error); return; }
         };
         let Some(next) = batch.iter().map(|m| m.id).max().filter(|id| *id > cursor) else { break };
         cursor = next;
         let last = batch.len() < 100;
         page.extend(batch);
         if last || !logic::replies(&page, target, original_author, options.include_pings, options.include_author).is_empty() { break; }
      }
      let matches = logic::replies(
         &page,
         target,
         original_author,
         options.include_pings,
         options.include_author,
      );
      if matches.is_empty() {
         EMPTY.set(Some((channel, target, sunbird::plugin::host::now())));
         toast("No replies found in the selected search range.");
         return;
      }
      let index = if options.choose_reply && matches.len() > 1 {
         let rows = matches
            .iter()
            .enumerate()
            .map(|(index, reply)| {
               let preview: String = reply
                  .content
                  .split_whitespace()
                  .collect::<Vec<_>>()
                  .join(" ")
                  .chars()
                  .take(90)
                  .collect();
               let label = if preview.is_empty() {
                  "Attachment or empty message"
               } else {
                  &preview
               };
               Choice {
                  label: format!("{}. {label}", index + 1),
                  icon: None,
                  danger: false,
               }
            })
            .collect();
         let Some(index) = choose(Some("Jump to a reply".into()), None, rows).await else {
            return;
         };
         index as usize
      } else {
         0
      };
      if let Some(reply) = matches.get(index)
         && let Err(error) = navigate(guild, channel, Some(reply.id))
      {
         toast(&format!("Could not jump to the reply ({}).", error.name()));
      }
   }
}
