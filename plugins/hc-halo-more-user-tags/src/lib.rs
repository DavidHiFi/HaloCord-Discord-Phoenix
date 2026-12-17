//! More user tags: Halo's MoreUserTags. In the open server, a tag after a member's name on
//! messages and in the member list for what they may do there: Owner, Admin, Staff (runs the
//! server, its channels or roles), Mod (deletes messages, kicks or bans), VC Mod (moves or mutes
//! people in calls) or Chat Mod (times people out), the first that fits. Roles come from what
//! Discord already keeps. Use it in place of Staff Tag, not beside it.
mod logic;

use std::{
   cell::RefCell,
   collections::{
      HashMap,
      HashSet,
   },
};

use logic::Tag as Kind;
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      defer,
      sleep,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   stores::{
      Cell,
      sql,
   },
   ui::{
      Decorator,
      Piece,
      Rendered,
      current_place,
      decorate,
   },
};
use sunbird_sdk::{
   Decoration,
   Event,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "owner", title = "Owner", description = "Whoever owns the server", default = true)]
   owner:       bool,
   #[setting(key = "admin", title = "Admin", description = "Members holding Administrator", default = true)]
   admin:       bool,
   #[setting(
      key = "staff",
      title = "Staff",
      description = "Members who can manage the server, its channels or its roles",
      default = true
   )]
   staff:       bool,
   #[setting(key = "mod", title = "Mod", description = "Members who can delete messages, kick or ban", default = true)]
   moderator:   bool,
   #[setting(
      key = "vcMod",
      title = "VC Mod",
      description = "Members who can move, mute or deafen people in calls",
      default = true
   )]
   vc_mod:      bool,
   #[setting(key = "chatMod", title = "Chat Mod", description = "Members who can time people out", default = true)]
   chat_mod:    bool,
   #[setting(key = "messages", title = "On messages", description = "After the author's name on messages", default = true)]
   messages:    bool,
   #[setting(key = "memberList", title = "In the member list", description = "After names in the member list", default = true)]
   member_list: bool,
   #[setting(key = "skipBots", title = "Skip bots", description = "No tag on bots", default = false)]
   skip_bots:   bool,
}

impl Options {
   const fn wants(&self, tag: Kind) -> bool {
      match tag {
         Kind::Owner => self.owner,
         Kind::Admin => self.admin,
         Kind::Staff => self.staff,
         Kind::Mod => self.moderator,
         Kind::VcMod => self.vc_mod,
         Kind::ChatMod => self.chat_mod,
      }
   }
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Created,
   Author,
   Member,
   Tick,
}

#[derive(Default)]
struct State {
   guild:   Option<u64>,
   owner:   Option<u64>,
   roles:   HashMap<u64, u64>,
   members: HashMap<u64, Vec<u64>>,
   bots:    HashSet<u64>,
   author:  Option<Decorator>,
   member:  Option<Decorator>,
   hooks:   Vec<Subscription>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn snowflake(value: &Value) -> Option<u64> {
   value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
}

fn ids(list: Option<Value>) -> Vec<u64> {
   list.map(|list| list.items()).unwrap_or_default().iter().filter_map(snowflake).collect()
}

fn redraw(state: &State, user: Option<u64>) {
   for decorator in [&state.author, &state.member].into_iter().flatten() {
      decorator.invalidate(user);
   }
}

type Loaded = (Option<u64>, HashMap<u64, u64>, HashMap<u64, Vec<u64>>, HashSet<u64>);

/// The open server's owner, each role's permissions and the members Discord keeps.
async fn load(guild: u64) -> Loaded {
   let mut owner = None;
   let mut roles = HashMap::new();
   let rows = sql("SELECT CAST(v AS TEXT) FROM guilds WHERE k = ?".to_owned(), vec![logic::key(guild)])
      .await
      .map(|rows| rows.rows)
      .unwrap_or_default();
   if let Some(Cell::Text(text)) = rows.first().and_then(|row| row.first())
      && let Some(json) = Value::parse(text)
   {
      owner = json.get("properties").and_then(|properties| properties.get("owner_id")).as_ref().and_then(snowflake);
      for role in json.get("roles").map(|list| list.items()).unwrap_or_default() {
         let Some(id) = role.get("id").as_ref().and_then(snowflake) else { continue };
         roles.insert(id, role.get("permissions").as_ref().and_then(snowflake).unwrap_or(0));
      }
   }
   let query = "SELECT ltrim(substr(k, 22), '0'), json_extract(CAST(v AS TEXT), '$.roles'), \
                json_extract(CAST(v AS TEXT), '$.user.bot') FROM members WHERE k LIKE ?";
   let rows = sql(query.to_owned(), vec![format!("{}:%", logic::key(guild))]).await.map(|rows| rows.rows).unwrap_or_default();
   let mut members = HashMap::new();
   let mut bots = HashSet::new();
   for row in rows {
      let Some(Cell::Text(user)) = row.first() else { continue };
      let Ok(user) = user.parse::<u64>() else { continue };
      let member_roles = match row.get(1) {
         Some(Cell::Text(text)) => ids(Value::parse(text)),
         _ => Vec::new(),
      };
      if matches!(row.get(2), Some(Cell::Integer(1))) {
         bots.insert(user);
      }
      members.insert(user, member_roles);
   }
   (owner, roles, members, bots)
}

/// Follows the open server, loading its roles when it changes.
async fn follow() {
   let place = place_with_guild().await;
   let guild = place.guild;
   if STATE.with_borrow(|state| state.guild) == guild {
      return;
   }
   let loaded = match guild {
      Some(guild) => load(guild).await,
      None => Default::default(),
   };
   if current_place().channel != place.channel {
      return;
   }
   if guild.is_some() {
      write(
         Level::Info,
         &format!("hc-halo-more-user-tags: open server has {} roles, {} known members", loaded.1.len(), loaded.2.len()),
      );
   }
   STATE.with_borrow_mut(|state| {
      state.guild = guild;
      (state.owner, state.roles, state.members, state.bots) = loaded;
      redraw(state, None);
   });
}


thread_local! {
   /// The last channel whose server was looked up, and that server.
   static GUILD_OF: std::cell::Cell<Option<(u64, Option<u64>)>> = const { std::cell::Cell::new(None) };
}

/// The server `channel` belongs to, from the key Phoenix's cache files the channel under, looked
/// up once per channel.
async fn guild_of(channel: u64) -> Option<u64> {
   if let Some((_, guild)) = GUILD_OF.get().filter(|(known, _)| *known == channel) {
      return guild;
   }
   let rows = sql("SELECT k FROM channels WHERE k LIKE ? LIMIT 1".to_owned(), vec![logic::channel_pattern(channel)]).await.ok()?.rows;
   let guild = match rows.first().and_then(|row| row.first()) {
      Some(Cell::Text(key)) => logic::guild_in_key(key),
      _ => None,
   };
   GUILD_OF.set(Some((channel, guild)));
   guild
}

/// The open place with its server: Sunbird's desktop place names only the channel.
async fn place_with_guild() -> sunbird::plugin::types::Place {
   let mut place = current_place();
   if place.guild.is_none()
      && let Some(channel) = place.channel
   {
      place.guild = guild_of(channel).await;
   }
   place
}

struct MoreUserTags;

#[sunbird_sdk::plugin(
   platform: "desktop",
   tags: Hook,
   settings: Options,
   grants: [gateway],
   enabled: false,
   description: "More user tags: Owner, Admin, Staff, Mod, VC Mod or Chat Mod after names, by what each member may do in the server",
   version: "0.1.1",
   author: "Halo",
)]
impl Plugin for MoreUserTags {
   async fn init() -> Result<(), String> {
      let none = Filter { channel: None, guild: None, author: None };
      let created =
         subscribe(Hook::Created.into(), Event::MessageCreate.name(), none).map_err(|err| format!("messages: {}", err.name()))?;
      let author = decorate(Hook::Author.into(), Decoration::AuthorName.name(), 0)
         .map_err(|err| format!("author-name: {}", err.name()))?;
      let member = decorate(Hook::Member.into(), Decoration::MemberName.name(), 0)
         .map_err(|err| format!("member-name: {}", err.name()))?;
      STATE.with_borrow_mut(|state| {
         state.hooks = vec![created];
         state.author = Some(author);
         state.member = Some(member);
      });
      follow().await;
      defer(Hook::Tick.into(), 0);
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _settings: Options) {
      STATE.with_borrow(|state| redraw(state, None));
   }

   async fn deferred(tag: Hook, _id: u64) {
      if tag != Hook::Tick {
         return;
      }
      // `place_changed` tells of another chat; this sees the chat close.
      sleep(2000).await;
      follow().await;
      defer(Hook::Tick.into(), 0);
   }

   async fn place_changed(_place: sunbird::plugin::types::Place) {
      follow().await;
   }

   async fn gateway_event(_tag: Hook, payload: &Payload) {
      let json = payload.json();
      let (Some(guild), Some(author)) = (json.get("guild_id").as_ref().and_then(snowflake), payload.author()) else {
         return;
      };
      let Some(member) = json.get("member") else { return };
      let member_roles = ids(member.get("roles"));
      let bot = json.get("author").and_then(|author| author.get("bot")).and_then(|bot| bot.boolean()).unwrap_or(false);
      STATE.with_borrow_mut(|state| {
         if state.guild != Some(guild) || state.members.get(&author) == Some(&member_roles) {
            return;
         }
         state.members.insert(author, member_roles);
         if bot {
            state.bots.insert(author);
         }
         redraw(state, Some(author));
      });
   }

   fn render(tag: Hook, user: u64) -> Option<Rendered> {
      let options = Options::load();
      if (tag == Hook::Author && !options.messages) || (tag == Hook::Member && !options.member_list) {
         return None;
      }
      let found = STATE.with_borrow(|state| {
         let guild = state.guild?;
         if options.skip_bots && state.bots.contains(&user) {
            return None;
         }
         let known = state.members.get(&user);
         if known.is_none() && state.owner != Some(user) {
            return None;
         }
         let member_roles = known.map(Vec::as_slice).unwrap_or_default();
         logic::tag(user, guild, state.owner, member_roles, &state.roles, |tag| options.wants(tag))
      })?;
      // Discord's member list crowns the owner itself.
      if found == Kind::Owner && tag == Hook::Member {
         return None;
      }
      Some(Rendered {
         pieces: vec![Piece { text: found.label().to_owned(), color: Some(found.color()), icons: Vec::new() }],
         tint:   None,
      })
   }
}
