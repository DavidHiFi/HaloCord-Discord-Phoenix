mod logic;

use std::{
   cell::RefCell,
   collections::{HashMap, HashSet},
};

use logic::Voice;
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   json::{
      Kind,
      Value,
   },
   ui::{
      Decorator,
      Glyph,
      GlyphArt,
      Piece,
      Rendered,
      decorate,
   },
};
use sunbird_sdk::{
   Decoration,
   Event,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "icon",
      title = "Show icon",
      description = "Draw a small person before the number",
      default = true
   )]
   icon:   bool,
   #[setting(
      key = "limits",
      title = "Show user limits",
      description = "Show 3/10 on channels that have a user limit",
      default = true
   )]
   limits: bool,
   #[setting(
      key = "color",
      title = "Color",
      description = "Hex color of the count. Empty follows Discord's muted text color",
      default = ""
   )]
   color:  String,
   #[setting(
      key = "hideFull",
      title = "Mark full channels",
      description = "Draw the count in red when a channel is at its user limit",
      default = true
   )]
   full:   bool,
   #[setting(
      key = "hideEmpty",
      title = "Hide empty channels",
      description = "Show no count on voice channels with nobody in them",
      default = true
   )]
   empty:  bool,
}

const MUTED: u32 = 0xFF94_9BA4;
const RED: u32 = 0xFFF2_3F43;
const PERSON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 12a4 4 0 1 0 0-8a4 4 0 0 0 0 8zm0 2c-4 0-8 2-8 5v1h16v-1c0-3-4-5-8-5z"/></svg>"#;
/// Voice and stage channel types.
const VOICE_TYPES: [u64; 2] = [2, 13];

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Ready,
   Supplemental,
   Guild,
   GuildGone,
   Voice,
   Passive,
   Channel,
   Draw,
}

#[derive(Default)]
struct State {
   voice:     Voice,
   limits:    HashMap<u64, u32>,
   rooms:     HashSet<u64>,
   hooks:     Vec<Subscription>,
   decorator: Option<Decorator>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::default();
}

fn id(json: &Value, key: &str) -> Option<u64> {
   json.get(key)?.unsigned()
}

impl State {
   fn redraw(&self, channels: &[u64]) {
      if let Some(decorator) = &self.decorator {
         for &channel in channels {
            decorator.invalidate(Some(channel));
         }
      }
   }

   /// One voice state: a seat in `channel_id`, or none when it is null.
   fn seat(&mut self, state: &Value, guild: u64) {
      let Some(user) = id(state, "user_id") else {
         return;
      };
      let guild = id(state, "guild_id").unwrap_or(guild);
      let changed = self.voice.set(guild, user, id(state, "channel_id"));
      self.redraw(&changed);
   }

   fn seats(&mut self, list: &Value, guild: u64) {
      if list.kind() == Kind::Array {
         for state in list.items() {
            self.seat(&state, guild);
         }
      }
   }

   fn channel(&mut self, channel: &Value) {
      let Some(id) = id(channel, "id") else {
         return;
      };
      let voice = channel
         .get("type")
         .and_then(|kind| kind.unsigned())
         .is_some_and(|kind| VOICE_TYPES.contains(&kind));
      let limit = channel
         .get("user_limit")
         .and_then(|limit| limit.unsigned())
         .and_then(|limit| u32::try_from(limit).ok())
         .filter(|&limit| voice && limit > 0);
      if voice {
         self.rooms.insert(id);
      } else {
         self.rooms.remove(&id);
      }
      match limit {
         Some(limit) => self.limits.insert(id, limit),
         None => self.limits.remove(&id),
      };
   }

   /// A whole server, as READY, READY_SUPPLEMENTAL and GUILD_CREATE send it.
   fn guild(&mut self, guild: &Value) {
      let Some(id) = id(guild, "id") else {
         return;
      };
      if let Some(states) = guild.get("voice_states") {
         let emptied = self.voice.clear_guild(id);
         self.redraw(&emptied);
         self.seats(&states, id);
      }
      if let Some(channels) = guild.get("channels").filter(|list| list.kind() == Kind::Array) {
         for channel in channels.items() {
            self.channel(&channel);
         }
      }
   }

   fn guilds(&mut self, json: &Value) {
      if let Some(guilds) = json.get("guilds").filter(|list| list.kind() == Kind::Array) {
         for guild in guilds.items() {
            self.guild(&guild);
         }
      }
   }

   fn passive(&mut self, json: &Value) {
      let guild = id(json, "guild_id").unwrap_or(0);
      if let Some(states) = json.get("updated_voice_states") {
         self.seats(&states, guild);
      }
      if let Some(gone) = json
         .get("removed_voice_states")
         .filter(|list| list.kind() == Kind::Array)
      {
         for user in gone.items() {
            if let Some(user) = user.unsigned() {
               let changed = self.voice.set(guild, user, None);
               self.redraw(&changed);
            }
         }
      }
      if let Some(channels) = json
         .get("updated_channels")
         .filter(|list| list.kind() == Kind::Array)
      {
         for channel in channels.items() {
            self.channel(&channel);
         }
      }
   }
}

struct VoiceCount;

#[sunbird_sdk::plugin(
   name: "Voice Count",
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Shows how many people sit in each voice channel, at the end of its row in the channel list",
   version: "0.1.0",
   author: "DavidHiFi",
   tags: Hook,
)]
impl Plugin for VoiceCount {
   async fn init() -> Result<(), String> {
      let all = || {
         Filter {
            channel: None,
            guild:   None,
            author:  None,
         }
      };
      let gateway = |err: sunbird::plugin::gateway::GatewayError| err.name().to_owned();
      let mut hooks = Vec::new();
      for (hook, event) in [
         (Hook::Ready, Event::Ready.name()),
         (Hook::Supplemental, Event::ReadySupplemental.name()),
         (Hook::Guild, Event::GuildCreate.name()),
         (Hook::GuildGone, Event::GuildDelete.name()),
         (Hook::Voice, Event::VoiceStateUpdate.name()),
         (Hook::Passive, Event::PassiveUpdateV2.name()),
         (Hook::Channel, Event::ChannelCreate.name()),
         (Hook::Channel, Event::ChannelUpdate.name()),
      ] {
         hooks.push(subscribe(hook.into(), event, all()).map_err(gateway)?);
      }
      let decorator = decorate(Hook::Draw.into(), Decoration::ChannelEnd.name(), 0)
         .map_err(|err| format!("channel-end: {}", err.name()))?;
      STATE.with_borrow_mut(|state| {
         state.hooks = hooks;
         state.decorator = Some(decorator);
      });
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _settings: Options) {
      STATE.with_borrow(|state| {
         if let Some(decorator) = &state.decorator {
            decorator.invalidate(None);
         }
      });
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      let json = payload.json();
      STATE.with_borrow_mut(|state| {
         match tag {
            Hook::Ready => {
               state.voice.clear();
               state.limits.clear();
               state.rooms.clear();
               state.guilds(&json);
               if let Some(decorator) = &state.decorator {
                  decorator.invalidate(None);
               }
            },
            Hook::Supplemental => state.guilds(&json),
            Hook::Guild => state.guild(&json),
            Hook::GuildGone => {
               if let Some(guild) = id(&json, "id") {
                  let emptied = state.voice.clear_guild(guild);
                  state.redraw(&emptied);
               }
            },
            Hook::Voice => state.seat(&json, 0),
            Hook::Passive => state.passive(&json),
            Hook::Channel => {
               state.channel(&json);
               if let Some(channel) = id(&json, "id") {
                  state.redraw(&[channel]);
               }
            },
            Hook::Draw => {},
         }
      });
   }

   fn render(_tag: Hook, channel: u64) -> Option<Rendered> {
      let options = Options::load();
      let (count, limit, room) = STATE.with_borrow(|state| {
         (
            state.voice.count(channel),
            state.limits.get(&channel).copied(),
            state.rooms.contains(&channel),
         )
      });
      if count == 0 && (options.empty || !room) {
         return None;
      }
      let full = options.full && limit.is_some_and(|limit| count >= limit);
      let color = if full {
         RED
      } else {
         hex(&options.color).unwrap_or(MUTED)
      };
      let icons = if options.icon {
         vec![Glyph {
            art:   GlyphArt::Svg(PERSON.to_owned()),
            color: Some(color),
            uri:   None,
         }]
      } else {
         Vec::new()
      };
      Some(Rendered {
         pieces: vec![Piece {
            text: logic::label(count, limit, options.limits),
            color: Some(color),
            icons,
         }],
         tint:   None,
      })
   }
}

fn hex(text: &str) -> Option<u32> {
   let hex = text.trim().trim_start_matches('#');
   (hex.len() == 6)
      .then(|| u32::from_str_radix(hex, 16).ok())
      .flatten()
      .map(|rgb| 0xFF00_0000 | rgb)
}
