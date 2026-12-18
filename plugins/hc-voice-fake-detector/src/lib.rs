mod logic;

use std::{
   cell::{
      Cell,
      RefCell,
   },
   collections::HashMap,
};

use logic::{
   Sample,
   Tracker,
};
use sunbird::plugin::{
   commands::{
      Command,
      Outcome,
      register,
   },
   discord::get,
   discord_write::command,
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      defer,
      now,
      sleep,
   },
   json::Value,
   types::Place,
   ui::{
      Decorator,
      Glyph,
      GlyphArt,
      PictureShape,
      Piece,
      Rendered,
      decorate,
      notify,
      notify_picture,
   },
   voice,
};
use sunbird_sdk::Decoration;

const LOOP: u32 = 1;
const NAMES: u32 = 2;
const COMMAND: u32 = 3;
const VOICE: u32 = 4;
const ROWS: u32 = 5;
/// How often the channel is checked while in voice. Discord's speaking flag flips every 50 ms, so
/// four looks a second still sees each pause between words of real talk.
const IN_VOICE_MS: u32 = 250;
/// The original's ghost.
const GHOST: &str = concat!(
   r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#ff5fa6" d="M12 2C7.58 2 4 5.58 4 "##,
   "10v10.4c0 .53.64.8 1.02.42l1.6-1.6a.6.6 0 0 1 .85 0l1.45 1.45c.23.24.62.24.85 0l1.45-1.45a.6.6 0 0 1 .85 ",
   "0l1.45 1.45c.24.24.62.24.86 0l1.44-1.45a.6.6 0 0 1 .86 0l1.6 1.6c.37.38 1.01.11 1.01-.42V10c0-4.42-3.58-8-8-8Z",
   r##""/><circle cx="9" cy="10.5" r="1.4" fill="#1a0e14"/><circle cx="15" cy="10.5" r="1.4" fill="#1a0e14"/></svg>"##
);

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "voiceRows",
      title = "Show in voice channels",
      description = "Show the indicator in voice channel user lists",
      default = true
   )]
   voice_rows:  bool,
   #[setting(
      key = "memberList",
      title = "Show in the member list",
      description = "Show the indicator next to names in the member list",
      default = true
   )]
   member_list: bool,
   #[setting(
      key = "fakeCamera",
      title = "Flag fake cameras",
      description = "Also flag people who show a camera icon but never send video. Can misfire if you have incoming video turned off or a very slow connection.",
      default = false
   )]
   fake_camera: bool,
   #[setting(
      key = "notify",
      title = "Notify",
      description = "Send a notification the first time someone is caught faking",
      default = true
   )]
   notify:      bool,
   #[setting(
      key = "speakingChecks",
      title = "How sure before marking",
      description = "How many times someone must be heard talking while shown as muted (four checks a second). Higher means fewer mistakes. 3 to 40",
      default = 8.0
   )]
   checks:      f64,
}

#[derive(Default)]
struct State {
   tracker: Tracker,
   names:   Option<Decorator>,
   /// The same mark on the rows under a voice channel, where the loader has them.
   rows:    Option<Decorator>,
   command: Option<Command>,
   hook:    Option<Subscription>,
   /// Display names and picture links already looked up, by user id.
   known:   HashMap<u64, (String, Option<String>)>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   static RUN: Cell<u64> = const { Cell::new(0) };
   /// Whether the looks are running.
   static ON: Cell<bool> = const { Cell::new(false) };
}

fn redraw(users: &[u64]) {
   STATE.with_borrow(|state| {
      for marks in [&state.names, &state.rows].into_iter().flatten() {
         for user in users {
            marks.invalidate(Some(*user));
         }
      }
   });
}

/// `user`'s display name and picture link.
async fn look_up(user: u64) -> (String, Option<String>) {
   if let Some(known) = STATE.with_borrow(|state| state.known.get(&user).cloned()) {
      return known;
   }
   let reply = get(format!("/users/{user}")).await.ok().filter(|reply| reply.status == 200);
   let Some(json) = reply.and_then(|reply| Value::parse(&reply.body)) else {
      return ("Someone".to_owned(), None);
   };
   let text = |key: &str| json.get(key).and_then(|value| value.text());
   let name = text("global_name").or_else(|| text("username")).unwrap_or_else(|| "Someone".to_owned());
   let picture =
      text("avatar").map(|hash| format!("https://cdn.discordapp.com/avatars/{user}/{hash}.png?size=128"));
   STATE.with_borrow_mut(|state| state.known.insert(user, (name.clone(), picture.clone())));
   (name, picture)
}

async fn announce(user: u64, text: impl Fn(&str) -> String) {
   let (name, picture) = look_up(user).await;
   let body = text(&name);
   match picture {
      Some(url) => notify_picture("FakeVoice caught", Some(&body), false, &url, PictureShape::Circle),
      None => notify("FakeVoice caught", Some(&body), false),
   }
}

/// Who the voice connection receives video from now.
async fn real_cameras() -> Option<Vec<u64>> {
   let reply = command("voice_media_stats".to_owned(), "{}".to_owned()).await.ok()?;
   let json = Value::parse(&reply)?;
   let mut real = Vec::new();
   for connection in json.get("connections")?.items() {
      // Streams have connections of their own. Cameras come over the channel's.
      if connection.get("context").and_then(|context| context.text()).as_deref() != Some("voice") {
         continue;
      }
      for section in connection.get("sections").map(|list| list.items()).unwrap_or_default() {
         if section.get("id").and_then(|id| id.text()).as_deref() != Some("video_recv") {
            continue;
         }
         let groups = section.get("groups").map(|list| list.items()).unwrap_or_default();
         real.extend(groups.iter().filter_map(|group| logic::subtitle_user(&group.get("subtitle")?.text()?)));
      }
   }
   Some(real)
}

/// One look at the channel. Gives back whether the account is in voice.
async fn look() -> bool {
   let people = match voice::participants(None).await {
      Ok(people) => people,
      Err(_) => {
         let cleared = STATE.with_borrow_mut(|state| state.tracker.clear());
         redraw(&cleared);
         return false;
      },
   };
   let seen: Vec<Sample> = people
      .iter()
      .map(|person| {
         Sample {
            user:     person.user,
            speaking: person.speaking,
            muted:    person.muted,
            deafened: person.deafened,
            video:    person.video,
         }
      })
      .collect();
   let options = Options::load();
   let needed = logic::samples(options.checks);
   let mut changes = STATE.with_borrow_mut(|state| state.tracker.step(&seen, current_user(), now(), needed));
   if options.fake_camera
      && STATE.with_borrow_mut(|state| state.tracker.cameras_due(now()))
      && let Some(real) = real_cameras().await
   {
      let cameras = STATE.with_borrow_mut(|state| state.tracker.cameras(&real, now()));
      changes.marked.extend(cameras.marked);
      changes.cleared.extend(cameras.cleared);
   }
   redraw(&changes.cleared);
   for (user, fake) in changes.marked {
      // Someone muted on this device may still show a speaking flag; leave them alone.
      if (fake.mute || fake.deaf) && voice::local_mute(user).await != Ok(false) {
         STATE.with_borrow_mut(|state| state.tracker.excuse(user));
         continue;
      }
      redraw(&[user]);
      if options.notify {
         announce(user, |name| logic::notice(name, fake)).await;
      }
   }
   true
}

fn restart() {
   let run = RUN.get() + 1;
   RUN.set(run);
   defer(LOOP, run);
}

struct VoiceFakeDetector;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [voice, gateway, discord_read, discord_write],
   description: "Flags people in your voice channel who fake their voice state: shown as muted or deafened but still talking, or showing a camera icon without sending video. The mark clears when they leave or genuinely unmute.",
   version: "0.3.1",
   author: "HaloCord (from TestCord's VoiceFakeDetector)",
   enabled: false,
)]
impl Plugin for VoiceFakeDetector {
   async fn init() -> Result<(), String> {
      let names = decorate(NAMES, Decoration::MemberName.name(), 0)
         .map_err(|err| format!("member-name: {}", err.name()))?;
      let command = register(COMMAND, "fakevoice", "List who in your voice channel is faking their voice state", None)
         .map_err(|err| format!("/fakevoice: {}", err.name()))?;
      let hook = subscribe(VOICE, "VOICE_STATE_UPDATE", Filter { channel: None, guild: None, author: None })
         .map_err(|err| err.name().to_owned())?;
      STATE.with_borrow_mut(|state| {
         state.hook = Some(hook);
         state.names = Some(names);
         state.rows = decorate(ROWS, "voice-user", 0).ok();
         state.command = Some(command);
      });
      restart();
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, _options: Options) {
      STATE.with_borrow(|state| {
         if let Some(names) = &state.names {
            names.invalidate(None);
         }
         if let Some(rows) = &state.rows {
            rows.invalidate(None);
         }
      });
   }

   /// Joining voice starts the looks; they stop by themselves once out of voice.
   async fn gateway_event(_tag: u32, payload: &Payload) {
      if ON.get() {
         return;
      }
      let json = payload.json();
      let mine = json.get("user_id").and_then(|user| user.unsigned()) == current_user();
      if mine && json.get("channel_id").and_then(|channel| channel.unsigned()).is_some() {
         restart();
      }
   }

   async fn deferred(_tag: u32, run: u64) {
      ON.set(true);
      // The voice engine connects a few seconds after the account shows up in the channel.
      let mut misses = 0;
      while RUN.get() == run && misses < 40 {
         misses = if look().await { 0 } else { misses + 1 };
         sleep(IN_VOICE_MS).await;
      }
      if RUN.get() == run {
         ON.set(false);
      }
   }

   async fn command(_tag: u32, _args: String, _place: Place) -> Outcome {
      let marked = STATE.with_borrow(|state| state.tracker.marked());
      let mut named = Vec::with_capacity(marked.len());
      for (user, fake) in marked {
         named.push((look_up(user).await.0, fake));
      }
      Outcome::Reply(logic::listing(&named))
   }

   fn render(tag: u32, id: u64) -> Option<Rendered> {
      let wanted = match tag {
         NAMES => Options::load().member_list,
         ROWS => Options::load().voice_rows,
         _ => false,
      };
      if !wanted {
         return None;
      }
      STATE.with_borrow(|state| state.tracker.mark(id))?;
      let icon = Glyph { art: GlyphArt::Svg(GHOST.to_owned()), color: None, uri: None };
      Some(Rendered { pieces: vec![Piece { text: String::new(), color: None, icons: vec![icon] }], tint: None })
   }
}
