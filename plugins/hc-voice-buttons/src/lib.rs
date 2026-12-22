mod logic;

use std::cell::RefCell;

use logic::{
   Action,
   Effect,
};
use sunbird::plugin::{
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   host::current_user,
   json::Value,
   log::{
      Level,
      write,
   },
   ui::{
      Action as UiAction,
      Choice,
      MenuAction,
      MenuTarget,
      add_menu_action,
      navigate,
      toast,
   },
   voice,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "muteRows",
      title = "Mute rows",
      description = "Mute and Unmute rows on a person's right-click menu, for yourself only",
      default = true
   )]
   mute:          bool,
   #[setting(
      key = "deafenRows",
      title = "Deafen rows",
      description = "Deafen and Undeafen rows, which also hide their video for you",
      default = true
   )]
   deafen:        bool,
   #[setting(
      key = "chatRow",
      title = "Message row",
      description = "A row that opens your DMs with them",
      default = true
   )]
   chat:          bool,
   #[setting(key = "muteLabel", title = "Mute row text", description = "What the mute row says", default = "Mute for me")]
   mute_label:    String,
   #[setting(key = "unmuteLabel", title = "Unmute row text", description = "What the unmute row says", default = "Unmute for me")]
   unmute_label:  String,
   #[setting(key = "deafenLabel", title = "Deafen row text", description = "What the deafen row says", default = "Deafen for me")]
   deafen_label:  String,
   #[setting(key = "undeafenLabel", title = "Undeafen row text", description = "What the undeafen row says", default = "Undeafen for me")]
   undeafen_label: String,
   #[setting(key = "chatLabel", title = "Message row text", description = "What the message row says", default = "Message")]
   chat_label:    String,
   #[setting(
      key = "announce",
      title = "Say what changed",
      description = "A small note after each change",
      default = true
   )]
   announce:      bool,
}

thread_local! {
   static ROWS: RefCell<Vec<UiAction>> = const { RefCell::new(Vec::new()) };
}

/// Registers the menu rows the settings ask for, taking the old ones down.
fn place(options: &Options) {
   let rows = logic::rows(
      options.mute,
      options.deafen,
      options.chat,
      &options.mute_label,
      &options.unmute_label,
      &options.deafen_label,
      &options.undeafen_label,
      &options.chat_label,
   );
   let placed: Vec<UiAction> = rows
      .into_iter()
      .filter_map(|row| {
         add_menu_action(row.tag, MenuTarget::User, &MenuAction {
            row:         Choice {
               label:  row.label,
               icon:   None,
               danger: false,
            },
            priority:    0,
            conditional: false,
            children:    Vec::new(),
         })
         .inspect_err(|err| {
            write(
               Level::Info,
               &format!("hc-voice-buttons: no menu row: {}", err.name()),
            );
         })
         .ok()
      })
      .collect();
   ROWS.with_borrow_mut(|held| *held = placed);
}

/// Why the voice engine said no, in plain words.
fn problem(err: &voice::VoiceError) -> &'static str {
   match err {
      voice::VoiceError::NotOnThisPlatform => "Voice is desktop only",
      voice::VoiceError::NotConnected => "Join a voice channel first",
      voice::VoiceError::BadArgument => "Discord refused that",
      voice::VoiceError::Failed => "The voice engine said no",
   }
}

/// Opens the DM with `user`, or says why it could not.
async fn open(user: u64) -> Result<(), String> {
   let reply = send(Write {
      method: WriteMethod::Post,
      path:   "/users/@me/channels".to_owned(),
      body:   Some(logic::open_body(user)),
   })
   .await
   .map_err(|err| format!("{err:?}"))?;
   if reply.status >= 300 {
      return Err(match reply.status {
         400 | 404 => "Discord doesn't know that user".to_owned(),
         403 => "Discord won't open a DM with that user".to_owned(),
         status => format!("Discord said {status}"),
      });
   }
   let channel = Value::parse(&reply.body)
      .and_then(|value| value.get("id"))
      .and_then(|id| id.unsigned().or_else(|| id.text()?.parse().ok()))
      .ok_or("Discord sent no channel")?;
   navigate(None, channel, None).map_err(|err| format!("could not show it ({})", err.name()))
}

/// Runs `effect` for `user` and says how it went.
async fn run(effect: Effect, user: u64) {
   let outcome = match effect {
      Effect::Mute => voice::set_local_mute(user, true).await,
      Effect::Unmute => voice::set_local_mute(user, false).await,
      Effect::Deafen => match voice::set_local_mute(user, true).await {
         Ok(()) => voice::set_local_video_off(user, true).await,
         Err(err) => Err(err),
      },
      Effect::Undeafen => {
         let muted = voice::set_local_mute(user, false).await;
         let video = voice::set_local_video_off(user, false).await;
         muted.and(video)
      },
      Effect::SelfMute => voice::set_self_mute(true).await,
      Effect::SelfUnmute => voice::set_self_mute(false).await,
      Effect::SelfDeafen => voice::set_self_deaf(true).await,
      Effect::SelfUndeafen => voice::set_self_deaf(false).await,
      Effect::Chat => {
         match open(user).await {
            Ok(()) => Ok(()),
            Err(err) => {
               toast(&format!("{}: {err}", logic::failed(effect)));
               return;
            },
         }
      },
   };
   let announce = Options::load().announce;
   match outcome {
      Ok(()) => {
         if announce {
            toast(logic::note(effect));
         }
      },
      Err(err) => toast(&format!("{}: {}", logic::failed(effect), problem(&err))),
   }
}

struct VoiceButtons;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [voice, discord_write],
   description: "Right-click anyone in a call to open their DMs, mute them, or deafen them for yourself",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for VoiceButtons {
   async fn init() -> Result<(), String> {
      place(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      place(&options);
   }

   async fn menu_action(tag: u32, _child: Option<u32>, target: MenuTarget, id: u64) {
      if !matches!(target, MenuTarget::User) {
         return;
      }
      let Some(action) = Action::from_tag(tag) else {
         return;
      };
      run(action.on(id == current_user()), id).await;
   }

   fn menu_action_visible(tag: u32, target: MenuTarget, id: u64) -> bool {
      if !matches!(target, MenuTarget::User) {
         return false;
      }
      Action::from_tag(tag).is_some_and(|action| action.visible(id == current_user()))
   }
}
