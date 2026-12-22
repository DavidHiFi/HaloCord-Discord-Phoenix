mod logic;

use std::cell::RefCell;

use logic::{
   Boom,
   Event,
   Rules,
};
use sunbird::plugin::{
   gateway::{
      Filter,
      GatewayError,
      Payload,
      Subscription,
      subscribe,
   },
   host::current_user,
   json::Value,
   stores::{
      Cell,
      sql,
   },
   ui::{
      current_place,
      play_sound,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "volume",
      title = "Volume (0 to 100)",
      description = "How loud the boom plays",
      default = 50.0
   )]
   volume:         f64,
   #[setting(
      key = "most",
      title = "Most booms per message",
      description = "A message with more moyais than this still booms only this many times (1 to 30)",
      default = 10.0
   )]
   most:           f64,
   #[setting(
      key = "messages",
      title = "Messages",
      description = "Boom for moyais in new messages",
      default = true
   )]
   messages:       bool,
   #[setting(
      key = "reactions",
      title = "Reactions",
      description = "Boom when someone reacts with a moyai",
      default = true
   )]
   reactions:      bool,
   #[setting(
      key = "voiceEffects",
      title = "Voice effects",
      description = "Boom when someone in your call sends a moyai voice effect",
      default = true
   )]
   voice_effects:  bool,
   #[setting(
      key = "anyChannel",
      title = "Every channel",
      description = "Boom for moyais anywhere you can see. Off booms only for the channel you have open",
      default = false
   )]
   any_channel:    bool,
   #[setting(
      key = "ignoreBots",
      title = "Leave out bots",
      description = "No boom for moyais from bots",
      default = true
   )]
   ignore_bots:    bool,
   #[setting(
      key = "ignoreBlocked",
      title = "Leave out blocked people",
      description = "No boom for moyais from people you blocked",
      default = true
   )]
   ignore_blocked: bool,
   #[setting(
      key = "ignoreMine",
      title = "Leave out my own",
      description = "No boom for moyais you send or react with yourself",
      default = false
   )]
   ignore_mine:    bool,
   #[setting(
      key = "pitch",
      title = "Boom pitch (Hz)",
      description = "The low note of the boom, from 30 to 400",
      default = 70.0
   )]
   pitch:          f64,
   #[setting(
      key = "ring",
      title = "Boom length (ms)",
      description = "How long each boom rings, from 80 to 3000",
      default = 900.0
   )]
   ring:           f64,
   #[setting(
      key = "gap",
      title = "Time between booms (ms)",
      description = "From one boom to the next when a message holds several, from 60 to 2000",
      default = 300.0
   )]
   gap:            f64,
}

/// Each subscription's tag, which says which event it is.
const MESSAGE: u32 = 0;
const REACTION: u32 = 1;
const VOICE: u32 = 2;

thread_local! {
   static HOOKS: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
}

fn id(json: &Value, key: &str) -> Option<u64> {
   let value = json.get(key)?;
   value.text().and_then(|text| text.parse().ok()).or_else(|| value.unsigned())
}

/// Whether the cache marks `user` as a bot, and whether you blocked them.
async fn bot_and_blocked(user: u64) -> (bool, bool) {
   let query = "SELECT \
      (SELECT coalesce(json_extract(CAST(v AS TEXT), '$.bot'), 0) FROM users \
         WHERE k = printf('%020d', ?1)), \
      (SELECT count(*) FROM relationships \
         WHERE k = printf('%020d', ?1) AND json_extract(CAST(v AS TEXT), '$.type') = 2)";
   let Ok(rows) = sql(query.to_owned(), vec![user.to_string()]).await else {
      return (false, false);
   };
   let truthy = |cell: Option<&Cell>| matches!(cell, Some(Cell::Integer(n)) if *n != 0);
   rows.rows.first().map_or((false, false), |row| (truthy(row.first()), truthy(row.get(1))))
}

fn rules(options: &Options) -> Rules {
   Rules {
      any_channel:    options.any_channel,
      ignore_bots:    options.ignore_bots,
      ignore_blocked: options.ignore_blocked,
      ignore_mine:    options.ignore_mine,
   }
}

fn boom(options: &Options, count: usize) {
   if count == 0 {
      return;
   }
   let wav = logic::wav(Boom { count, pitch: options.pitch, ring: options.ring, gap: options.gap });
   let _ = play_sound(Some(&wav), logic::volume(options.volume));
}

/// The moyai count and the person behind `payload`, when its event is switched on.
fn moyais(tag: u32, payload: &Payload, json: &Value, options: &Options) -> Option<(usize, Option<u64>, bool)> {
   let most = logic::whole(options.most, 30);
   let emoji_name = || json.get("emoji")?.get("name")?.text();
   match tag {
      MESSAGE if options.messages => {
         let count = logic::count(&payload.content()?, most);
         let bot = json.get("author").and_then(|author| author.get("bot")?.boolean());
         Some((count, payload.author(), bot.unwrap_or(false)))
      },
      REACTION if options.reactions => {
         let count = usize::from(logic::is_moyai(&emoji_name()?));
         let bot = json
            .get("member")
            .and_then(|member| member.get("user")?.get("bot")?.boolean());
         Some((count, id(json, "user_id"), bot.unwrap_or(false)))
      },
      VOICE if options.voice_effects => {
         Some((usize::from(logic::is_moyai(&emoji_name()?)), id(json, "user_id"), false))
      },
      _ => None,
   }
}

struct Moyai;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   enabled: false,
   description: "Plays a boom for each moyai sent, reacted or played as a voice effect",
   version: "0.1.0",
   author: "Halo (from Equicord's Moyai)",
)]
impl Plugin for Moyai {
   async fn init() -> Result<(), String> {
      let none = || Filter { channel: None, guild: None, author: None };
      let mut hooks = Vec::new();
      for (tag, event) in
         [(MESSAGE, "MESSAGE_CREATE"), (REACTION, "MESSAGE_REACTION_ADD"), (VOICE, "VOICE_CHANNEL_EFFECT_SEND")]
      {
         match subscribe(tag, event, none()) {
            Ok(hook) => hooks.push(hook),
            // A build without voice effects still booms for messages and reactions.
            Err(GatewayError::NotInThisBuild) if tag == VOICE => {},
            Err(err) => return Err(format!("{event}: {}", err.name())),
         }
      }
      HOOKS.set(hooks);
      Ok(())
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let options = Options::load();
      let json = payload.json();
      let Some((count, user, bot)) = moyais(tag, payload, &json, &options) else { return };
      if count == 0 {
         return;
      }
      let (cached_bot, blocked) = match user {
         Some(user) if options.ignore_bots || options.ignore_blocked => bot_and_blocked(user).await,
         _ => (false, false),
      };
      let event = Event {
         channel: payload.channel().or_else(|| id(&json, "channel_id")),
         open:    current_place().channel,
         bot:     bot || cached_bot,
         blocked,
         mine:    user.is_some() && user == current_user(),
         voice:   tag == VOICE,
      };
      if logic::admit(&event, &rules(&options)) {
         boom(&options, count);
      }
   }
}
