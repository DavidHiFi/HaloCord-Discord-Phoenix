mod logic;

use std::{
   cell::RefCell,
   collections::{
      HashMap,
      HashSet,
   },
};

use logic::Standing;
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::defer,
   stores::{
      Cell,
      sql,
   },
   ui::{
      Decorator,
      Piece,
      Rendered,
      decorate,
   },
};
use sunbird_sdk::{
   Decoration,
   Event,
};

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum Style {
   #[choice(value = "badge", label = "Cross only")]
   Badge,
   #[choice(value = "label", label = "Cross and label")]
   Label,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "indicatorStyle",
      title = "Style",
      description = "Draw a red cross beside the name, or the cross with a label",
      default = Style::Badge
   )]
   style: Style,
   #[setting(
      key = "label",
      title = "Label",
      description = "Text after the cross when the style is cross and label",
      default = "Left"
   )]
   label: String,
   #[setting(
      key = "color",
      title = "Colour",
      description = "Hex colour of the mark, like #ED4245",
      default = "#ED4245"
   )]
   color: String,
   #[setting(
      key = "skipBots",
      title = "Skip bots",
      description = "Never mark bots, even when they are gone",
      default = false
   )]
   bots:  bool,
}

const RED: u32 = 0xFFED_4245;

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Header,
   MessageCreate,
   MemberAdd,
   MemberRemove,
}

#[derive(sunbird_sdk::FromJson)]
struct User {
   id:  Option<u64>,
   bot: Option<bool>,
}

#[derive(sunbird_sdk::FromJson)]
struct Message {
   author:     Option<User>,
   channel_id: Option<u64>,
   guild_id:   Option<u64>,
   webhook_id: Option<u64>,
}

#[derive(sunbird_sdk::FromJson)]
struct MemberEvent {
   guild_id: Option<u64>,
   user:     Option<User>,
}

/// Who wrote a message, and where.
#[derive(Clone, Copy)]
struct Author {
   user:  u64,
   /// `None` for DMs, webhooks and, with skip bots on, bots: nothing to mark.
   guild: Option<u64>,
   bot:   bool,
}

#[derive(Default)]
struct State {
   authors: HashMap<u64, Author>,
   /// `(guild, user)` to whether they are still in it.
   members: HashMap<(u64, u64), bool>,
   /// Messages whose cache rows were asked for already.
   read:    HashSet<u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   static HEADER: RefCell<Option<Decorator>> = const { RefCell::new(None) };
   static SUBSCRIPTIONS: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
}

/// Keeps memory flat in long sessions; dropped entries are read again when shown.
const MAX_REMEMBERED: usize = 6000;

fn author_of(message: &Message, guild: Option<u64>) -> Option<Author> {
   let author = message.author.as_ref()?;
   Some(Author {
      user:  author.id?,
      guild: if message.webhook_id.is_some() { None } else { guild.or(message.guild_id) },
      bot:   author.bot.unwrap_or(false),
   })
}

fn remember(id: u64, author: Author) {
   STATE.with_borrow_mut(|state| {
      if state.authors.len() >= MAX_REMEMBERED {
         state.authors.clear();
         state.members.clear();
         state.read.clear();
      }
      state.authors.insert(id, author);
   });
}

async fn first_text(query: &str, key: String) -> Option<String> {
   let rows = sql(query.to_owned(), vec![key]).await.ok()?;
   match rows.rows.into_iter().next()?.into_iter().next()? {
      Cell::Text(text) => Some(text),
      Cell::Blob(bytes) => String::from_utf8(bytes).ok(),
      Cell::Integer(number) => Some(number.to_string()),
      _ => None,
   }
}

/// Reads the message, its channel's server, and the author's member row from the cache.
/// Member keys are `guild:user`, both zero-padded to 20 digits.
async fn read_cache(id: u64) {
   if !STATE.with_borrow(|state| state.authors.contains_key(&id)) {
      let query = "SELECT CAST(v AS TEXT) FROM messages WHERE k LIKE ? LIMIT 1";
      let Some(message) = first_text(query, format!("%:{id:020}")).await.and_then(|text| Message::parse(&text))
      else {
         return;
      };
      let mut guild = message.guild_id;
      if guild.is_none()
         && let Some(channel) = message.channel_id
      {
         let query = "SELECT json_extract(CAST(v AS TEXT), '$.guild_id') FROM channels WHERE k LIKE ? LIMIT 1";
         guild = first_text(query, format!("%:{channel:020}"))
            .await
            .and_then(|text| text.trim_matches('"').parse().ok());
      }
      let Some(author) = author_of(&message, guild) else {
         return;
      };
      remember(id, author);
   }
   let Some(Author {
      user,
      guild: Some(guild),
      ..
   }) = STATE.with_borrow(|state| state.authors.get(&id).copied())
   else {
      return;
   };
   if STATE.with_borrow(|state| state.members.contains_key(&(guild, user))) {
      return;
   }
   // Only judge servers the client knows; a missing server row says nothing about the person.
   let known = first_text("SELECT k FROM guilds WHERE k = ? LIMIT 1", format!("{guild:020}"))
      .await
      .is_some();
   if !known {
      return;
   }
   let member = first_text("SELECT k FROM members WHERE k = ? LIMIT 1", format!("{guild:020}:{user:020}"))
      .await
      .is_some();
   STATE.with_borrow_mut(|state| state.members.insert((guild, user), member));
}

fn standing(state: &State, author: Author, skip_bots: bool) -> Standing {
   let Some(guild) = author.guild else {
      return Standing::Stays;
   };
   if skip_bots && author.bot {
      return Standing::Stays;
   }
   match state.members.get(&(guild, author.user)) {
      Some(true) => Standing::Stays,
      Some(false) => Standing::Left,
      None => Standing::Unknown,
   }
}

fn redraw(id: Option<u64>) {
   HEADER.with_borrow(|header| {
      if let Some(header) = header {
         header.invalidate(id);
      }
   });
}

struct DeadMembers;

#[sunbird_sdk::plugin(
   name: "Dead Members",
   settings: Options,
   tags: Hook,
   grants: [gateway],
   description: "Marks messages from people who have since left the server",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for DeadMembers {
   async fn init() -> Result<(), String> {
      let all = Filter {
         channel: None,
         guild:   None,
         author:  None,
      };
      SUBSCRIPTIONS.set(vec![
         subscribe(Hook::MessageCreate.into(), Event::MessageCreate.name(), all)?,
         subscribe(Hook::MemberAdd.into(), "GUILD_MEMBER_ADD", all)?,
         subscribe(Hook::MemberRemove.into(), "GUILD_MEMBER_REMOVE", all)?,
      ]);
      let header = decorate(Hook::Header.into(), Decoration::MessageHeader.name(), 0)
         .map_err(|err| err.name().to_owned())?;
      HEADER.set(Some(header));
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _settings: Options) {
      redraw(None);
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      let json = payload.json();
      match tag {
         Hook::MessageCreate => {
            let (Some(id), Some(message)) = (payload.id(), Message::from_json(json)) else {
               return;
            };
            if let Some(author) = author_of(&message, None) {
               remember(id, author);
               // Someone sending in a server is in it.
               if let Some(guild) = author.guild {
                  STATE.with_borrow_mut(|state| state.members.insert((guild, author.user), true));
               }
            }
         },
         Hook::MemberAdd | Hook::MemberRemove => {
            let Some(event) = MemberEvent::from_json(json) else {
               return;
            };
            let (Some(guild), Some(user)) = (event.guild_id, event.user.and_then(|user| user.id)) else {
               return;
            };
            let stays = matches!(tag, Hook::MemberAdd);
            STATE.with_borrow_mut(|state| state.members.insert((guild, user), stays));
            redraw(None);
         },
         Hook::Header => {},
      }
   }

   fn render(_tag: Hook, id: u64) -> Option<Rendered> {
      let options = Options::load();
      let now = STATE.with_borrow_mut(|state| {
         let now = state
            .authors
            .get(&id)
            .copied()
            .map_or(Standing::Unknown, |author| standing(state, author, options.bots));
         if now == Standing::Unknown && state.read.insert(id) {
            defer(Hook::Header.into(), id);
         }
         now
      });
      let text = logic::mark(now, matches!(options.style, Style::Label), &options.label)?;
      let color = logic::color(&options.color).unwrap_or(RED);
      Some(Rendered {
         pieces: vec![Piece {
            text,
            color: Some(color),
            icons: Vec::new(),
         }],
         tint:   None,
      })
   }

   async fn deferred(_tag: Hook, id: u64) {
      read_cache(id).await;
      redraw(Some(id));
   }
}
