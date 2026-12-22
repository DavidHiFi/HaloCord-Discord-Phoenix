mod logic;

use std::cell::RefCell;

use logic::{
   CLIPS,
   Voice,
   Wobble,
};
use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      now,
   },
   http::{
      Method,
      Request,
      fetch,
   },
   log::{
      Level,
      write,
   },
   stores::{
      Cell,
      sql,
   },
   ui::{
      current_place,
      play_sound,
      toast,
   },
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Quality {
   #[choice(value = "high", label = "High")]
   High,
   #[choice(value = "med", label = "Medium")]
   Medium,
   #[choice(value = "low", label = "Low")]
   Low,
   #[choice(value = "lowest", label = "Lowest")]
   Lowest,
}

impl Quality {
   const fn folder(self) -> &'static str {
      match self {
         Self::High => "high",
         Self::Medium => "med",
         Self::Low => "low",
         Self::Lowest => "lowest",
      }
   }
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "volume",
      title = "Volume (0 to 100)",
      description = "How loud the voices play",
      default = 50.0
   )]
   volume:    f64,
   #[setting(
      key = "speed",
      title = "Speed",
      description = "How fast the voices talk, from 0.25 to 4. 1 is normal",
      default = 1.0
   )]
   speed:     f64,
   #[setting(
      key = "pitch",
      title = "Pitch",
      description = "How high the voices are, from 0.25 to 3. 1 is normal",
      default = 1.0
   )]
   pitch:     f64,
   #[setting(
      key = "wobble",
      title = "Pitch wobble",
      description = "How much each letter's pitch wanders, from 0 to 1",
      default = 0.15
   )]
   wobble:    f64,
   #[setting(
      key = "rise",
      title = "Questions rise",
      description = "Raise the pitch at the end of a message ending in ?",
      default = true
   )]
   rise:      bool,
   #[setting(
      key = "messageLengthLimit",
      title = "Longest message (letters)",
      description = "Longer messages stay quiet, from 1 to 500",
      default = 50.0
   )]
   longest:   f64,
   #[setting(
      key = "processOwnMessages",
      title = "My own messages",
      description = "Talk for messages you send too",
      default = true
   )]
   mine:      bool,
   #[setting(
      key = "ignoreBots",
      title = "Leave out bots",
      description = "Stay quiet for messages from bots",
      default = true
   )]
   bots:      bool,
   #[setting(
      key = "ignoreBlocked",
      title = "Leave out blocked people",
      description = "Stay quiet for messages from people you blocked",
      default = true
   )]
   blocked:   bool,
   #[setting(
      key = "anyChannel",
      title = "Every channel",
      description = "Talk for messages anywhere you can see. Off talks only in the channel you have open",
      default = false
   )]
   anywhere:  bool,
   #[setting(
      key = "soundQuality",
      title = "Sound set",
      description = "Which set of voice clips to use",
      default = Quality::High
   )]
   quality:   Quality,
   #[setting(
      key = "soundBase",
      title = "Where the clips come from",
      description = "The web folder holding the high, med, low and lowest clip folders",
      default = "https://raw.githubusercontent.com/Equicord/Equibored/main/sounds/animalese"
   )]
   base:      String,
}

/// One clip set, as downloaded.
struct Set {
   key:   String,
   rate:  u32,
   clips: Vec<Vec<i16>>,
}

#[derive(Default)]
struct State {
   hook:    Option<Subscription>,
   set:     Option<Set>,
   loading: bool,
   failed:  Option<String>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn log(text: &str) {
   write(Level::Info, &format!("hc-animalese: {text}"));
}

fn set_key(options: &Options) -> String {
   format!("{}/{}", options.base.trim_end_matches('/'), options.quality.folder())
}

/// Downloads the 30 clips of the chosen set, once.
async fn load(options: &Options) -> bool {
   let key = set_key(options);
   let ready = STATE.with_borrow(|state| state.set.as_ref().is_some_and(|set| set.key == key));
   if ready {
      return true;
   }
   if STATE.with_borrow(|state| state.loading || state.failed.as_deref() == Some(&key)) {
      return false;
   }
   STATE.with_borrow_mut(|state| state.loading = true);
   let mut clips = Vec::with_capacity(CLIPS);
   let mut rate = 44_100;
   let mut problem = None;
   for index in 0..CLIPS {
      let request = Request {
         method:  Method::Get,
         url:     format!("{key}/{}", logic::clip_name(index)),
         headers: Vec::new(),
         body:    None,
      };
      match fetch(request).await {
         Ok(response) if response.status < 300 => {
            if let Some((clip_rate, samples)) = logic::read_wav(&response.body) {
               rate = clip_rate;
               clips.push(samples);
            } else {
               problem = Some(format!("{} is not a 16-bit WAV", logic::clip_name(index)));
               break;
            }
         },
         Ok(response) => {
            problem = Some(format!("{} answered {}", logic::clip_name(index), response.status));
            break;
         },
         Err(err) => {
            problem = Some(format!("{}: {err:?}", logic::clip_name(index)));
            break;
         },
      }
   }
   STATE.with_borrow_mut(|state| {
      state.loading = false;
      if let Some(problem) = &problem {
         state.failed = Some(key.clone());
         log(&format!("could not get the voice clips: {problem}"));
         toast("Animalese: could not download the voice clips, so it stays quiet. Check the clip folder setting");
      } else {
         state.failed = None;
         state.set = Some(Set { key, rate, clips });
      }
   });
   problem.is_none()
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

fn speak(options: &Options, text: &str) {
   let said = logic::clips(text);
   if said.is_empty() {
      return;
   }
   let voice = Voice {
      speed:  options.speed,
      pitch:  options.pitch,
      wobble: options.wobble,
      rise:   options.rise,
   };
   let question = text.trim_end().ends_with('?');
   let wav = STATE.with_borrow(|state| {
      let set = state.set.as_ref()?;
      let samples = logic::mix(&set.clips, &said, voice, set.rate, question, &mut Wobble::new(now()));
      Some(logic::wav(&samples, logic::play_rate(set.rate, options.pitch)))
   });
   if let Some(wav) = wav {
      #[expect(clippy::cast_possible_truncation, reason = "clamped to 100")]
      let volume = logic::whole(options.volume, 0, 100, 50) as u8;
      if let Err(err) = play_sound(Some(&wav), volume) {
         log(&format!("could not play: {}", err.name()));
      }
   }
}

struct Animalese;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, http],
   enabled: false,
   description: "Reads new messages out in Animal Crossing style babble",
   version: "0.1.0",
   author: "Halo (from Equicord's Animalese)",
)]
impl Plugin for Animalese {
   async fn init() -> Result<(), String> {
      let filter = Filter {
         channel: None,
         guild:   None,
         author:  None,
      };
      let hook = subscribe(0, "MESSAGE_CREATE", filter).map_err(|err| format!("MESSAGE_CREATE: {}", err.name()))?;
      STATE.with_borrow_mut(|state| state.hook = Some(hook));
      load(&Options::load()).await;
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::Quality | OptionsKey::Base) {
         STATE.with_borrow_mut(|state| state.failed = None);
         load(&options).await;
      }
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      let options = Options::load();
      let Some(text) = payload.content() else {
         return;
      };
      let longest = logic::whole(options.longest, 1, 500, 50) as usize;
      if logic::skip(&text, longest) {
         return;
      }
      if !options.anywhere && payload.channel() != current_place().channel {
         return;
      }
      let author = payload.author();
      if !options.mine && author.is_some() && author == current_user() {
         return;
      }
      let json = payload.json();
      let flagged_bot = json.get("author").and_then(|author| author.get("bot")?.boolean()).unwrap_or(false);
      if options.bots && flagged_bot {
         return;
      }
      if let Some(author) = author
         && (options.bots || options.blocked)
         && author != current_user().unwrap_or(0)
      {
         let (bot, blocked) = bot_and_blocked(author).await;
         if (options.bots && bot) || (options.blocked && blocked) {
            return;
         }
      }
      if load(&options).await {
         speak(&options, &text);
      }
   }
}
