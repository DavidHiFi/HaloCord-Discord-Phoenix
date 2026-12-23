mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use sunbird::plugin::{
   gateway::{
      Filter,
      GatewayError,
      Payload,
      Subscription,
      subscribe,
   },
   host::current_user,
   json::Kind as JsonKind,
   log::{
      Level,
      write,
   },
   settings::{
      self,
      Choice as SettingChoice,
      Kind,
      Select,
      Spec,
      SwitchSpec,
      Value,
   },
   stores::{
      Cell as SqlCell,
      sql,
   },
   types::{
      Icon,
      Place,
   },
   ui::{
      Button,
      ButtonStyle,
      Choice,
      Component,
      Mounted,
      Node,
      choose,
      mount,
      toast,
   },
   voice::{
      self,
      VoiceError,
      VoiceState,
   },
};
use sunbird_sdk::{
   Event,
   Slot,
};

use crate::logic::{
   AlertFor,
   Channel,
   ChannelField,
   Voice,
   Watch,
};

const TITLE: &str = "Voice Move Alerts";
const OPEN: &str = "openVoiceMoveAlerts";
const ALERT_FOR: &str = "alertFor";
const SHOW_TOAST: &str = "showToast";
const PANEL: u32 = 1;
const ICON: &str = concat!(
   r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
   r#"<path d="M18 8a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9M10 21h4"/></svg>"#,
);
const ALERT_ICON: &str = concat!(
   r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
   r#"<path d="M18 8a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9M10 21h4"/>"#,
   r##"<path d="M12 6v4m0 3h.01" stroke="#f9e2af"/></svg>"##,
);

#[derive(Default)]
struct Session {
   user:         Option<u64>,
   watch:        Watch,
   revision:     u32,
   subscription: Option<Subscription>,
}

impl Session {
   fn update(&mut self, watch: Watch, subscription: Option<Subscription>) {
      self.watch = watch;
      self.revision = self.revision.wrapping_add(1);
      self.subscription = subscription;
   }
}

thread_local! {
   static SESSION: RefCell<Session> = RefCell::new(Session::default());
   static BUTTON: RefCell<Option<(Node, Mounted)>> = const { RefCell::new(None) };
   static OPENING: Cell<bool> = const { Cell::new(false) };
}

fn define_settings() {
   let option = |value: &str, label: &str| {
      SettingChoice {
         value: value.to_owned(),
         label: label.to_owned(),
      }
   };
   settings::define(&[
      Spec {
         key:         OPEN.to_owned(),
         title:       "Open Voice Move Alerts".to_owned(),
         description: Some("Check your current voice channel or manage the alert.".to_owned()),
         kind:        Kind::Button(Some(Icon::Svg(ICON.to_owned()))),
      },
      Spec {
         key:         ALERT_FOR.to_owned(),
         title:       "Alert me about".to_owned(),
         description: Some(
            "Watching ends on the first change, even if it is filtered out.".to_owned(),
         ),
         kind:        Kind::Select(Select {
            default: "both".to_owned(),
            options: vec![
               option("both", "Moves and disconnects"),
               option("moves", "Moves only"),
               option("disconnects", "Disconnects only"),
            ],
         }),
      },
      Spec {
         key:         SHOW_TOAST.to_owned(),
         title:       "Show a brief message".to_owned(),
         description: Some("Also show the alert as a short message inside Discord.".to_owned()),
         kind:        Kind::Switch(SwitchSpec {
            default: true,
            holds:   None,
         }),
      },
   ]);
}

fn face(watch: Watch) -> Component {
   let (label, icon) = match watch {
      Watch::Idle => (TITLE, ICON),
      Watch::Armed(_) => ("Voice Move Alerts (armed)", ICON),
      Watch::Alert(_) => ("Voice Move Alerts (unread alert)", ALERT_ICON),
   };
   Component::Button(Button {
      label:    label.to_owned(),
      icon:     Some(Icon::Svg(icon.to_owned())),
      style:    ButtonStyle::Icon,
      active:   watch != Watch::Idle,
      disabled: false,
   })
}

fn refresh_button() {
   let watch = SESSION.with_borrow(|session| session.watch);
   BUTTON.with_borrow(|button| {
      if let Some((node, _)) = button {
         let _ = node.update(&face(watch));
      }
   });
}

fn reset_account(user: Option<u64>) {
   SESSION.with_borrow_mut(|session| {
      session.user = user;
      session.update(Watch::Idle, None);
   });
   refresh_button();
}

fn observe(voice: Voice, revision: u32) {
   let mode = match settings::get(ALERT_FOR) {
      Value::Text(value) => AlertFor::from_setting(&value),
      _ => AlertFor::Both,
   };
   let changed = SESSION.with_borrow_mut(|session| {
      if session.revision != revision {
         return None;
      }
      let next = session.watch.observe(voice, mode);
      (next != session.watch).then(|| {
         session.update(next, None);
         next
      })
   });
   if let Some(watch) = changed {
      refresh_button();
      if let Watch::Alert(change) = watch
         && !matches!(settings::get(SHOW_TOAST), Value::Switch(false))
      {
         toast(change.message());
      }
   }
}

async fn read_voice() -> Voice {
   match voice::state().await {
      Ok(VoiceState {
         connected: true,
         channel: Some(id),
         guild,
         ..
      }) if id != 0 => Voice::Connected(Channel { id, guild }),
      Ok(VoiceState { channel: None, .. }) | Err(VoiceError::NotConnected) => Voice::Disconnected,
      Ok(_) => Voice::Connecting,
      Err(_) => Voice::Unavailable,
   }
}

async fn channel_name(user: u64, channel: Channel) -> Option<String> {
   let guild = channel.guild?;
   let rows = sql(
      "SELECT json_extract(CAST(v AS TEXT), '$.name') FROM channels WHERE k = ? AND (SELECT \
       CAST(json_extract(CAST(v AS TEXT), '$.id') AS TEXT) FROM meta WHERE k = 'me') = ?".to_owned(),
      vec![format!("{guild:020}:{:020}", channel.id), user.to_string()],
   )
   .await
   .ok()?
   .rows;
   let [SqlCell::Text(name)] = rows.first()?.as_slice() else {
      return None;
   };
   let name: String = name
      .trim()
      .chars()
      .filter(|ch| !ch.is_control())
      .take(100)
      .collect();
   (!name.trim().is_empty()).then_some(name)
}

async fn current_channel_text(user: u64, voice: Voice) -> String {
   match voice {
      Voice::Connected(channel) => {
         match channel_name(user, channel).await {
            Some(name) => format!("Current voice channel\n{name}"),
            None if channel.guild.is_none() => {
               format!("Current private voice call\n{}", channel.id)
            },
            None => format!("Current voice channel\n{}", channel.id),
         }
      },
      Voice::Disconnected => "You are outside voice.".to_owned(),
      Voice::Connecting => "Waiting for Discord to confirm your voice connection.".to_owned(),
      Voice::Unavailable => "Your current voice channel could not be checked.".to_owned(),
   }
}

async fn arm(user: u64, shown: Channel, revision: u32) {
   let checked = read_voice().await;
   if current_user() != Some(user) {
      return;
   }
   let result: Result<bool, GatewayError> = SESSION.with_borrow_mut(|session| {
      if session.revision != revision || session.user != Some(user) {
         return Ok(false);
      }
      let Some(next) = session.watch.arm(shown, checked) else {
         return Ok(false);
      };
      let subscription = subscribe(
         revision.wrapping_add(1),
         Event::VoiceStateUpdate.name(),
         Filter {
            channel: None,
            guild:   None,
            author:  Some(user),
         },
      )?;
      session.update(next, Some(subscription));
      Ok(true)
   });
   match result {
      Ok(true) => {
         refresh_button();
         toast("Voice alert armed in this channel.");
      },
      Ok(false) => toast("Check your current voice channel again before arming."),
      Err(_) => toast("Voice alerts could not start on this Discord build."),
   }
}

enum Action {
   Close,
   Arm(Channel),
   Stop,
   Dismiss,
}

impl Action {
   fn choice(&self, watch: Watch) -> Choice {
      let label = match self {
         Self::Close => "Close",
         Self::Arm(_) if matches!(watch, Watch::Alert(_)) => "Re-arm here",
         Self::Arm(_) => "Arm here",
         Self::Stop => "Disarm",
         Self::Dismiss => "Dismiss alert",
      };
      Choice {
         label:  label.to_owned(),
         icon:   None,
         danger: false,
      }
   }
}

async fn open_controls() {
   let Some(user) = current_user() else {
      reset_account(None);
      toast("Sign in to Discord to check your current voice channel.");
      return;
   };
   if SESSION.with_borrow(|session| session.user != Some(user)) {
      reset_account(Some(user));
   }
   let before = SESSION.with_borrow(|session| session.revision);
   let voice = read_voice().await;
   let channel = current_channel_text(user, voice).await;
   if current_user() != Some(user) {
      return;
   }
   observe(voice, before);
   let (watch, revision) = SESSION.with_borrow(|session| (session.watch, session.revision));
   let (status, mut actions) = match watch {
      Watch::Idle => ("Alerts are off.".to_owned(), vec![Action::Close]),
      Watch::Armed(_) => {
         ("Armed for one voice change.".to_owned(), vec![
            Action::Close,
            Action::Stop,
         ])
      },
      Watch::Alert(change) => {
         (change.message().to_owned(), vec![
            Action::Close,
            Action::Dismiss,
         ])
      },
   };
   if !matches!(watch, Watch::Armed(_))
      && let Voice::Connected(here) = voice
   {
      actions.push(Action::Arm(here));
   }
   let message = format!("{channel}\n\n{status}");
   let choices = actions.iter().map(|action| action.choice(watch)).collect();
   let picked = choose(Some(TITLE.to_owned()), Some(message), choices).await;
   if current_user() != Some(user) {
      return;
   }
   match picked.and_then(|index| actions.get(index as usize)) {
      Some(Action::Arm(channel)) => arm(user, *channel, revision).await,
      Some(Action::Stop | Action::Dismiss) => {
         SESSION.with_borrow_mut(|session| {
            if session.revision == revision && session.user == Some(user) {
               session.update(Watch::Idle, None);
            }
         });
         refresh_button();
      },
      _ => {},
   }
}

struct Controls;

impl Controls {
   async fn open() {
      if !OPENING.replace(true) {
         let _guard = Self;
         open_controls().await;
      }
   }
}

impl Drop for Controls {
   fn drop(&mut self) {
      OPENING.set(false);
   }
}

struct VoiceMoveAlerts;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [gateway, voice],
   description: "Check your current voice channel and get a one-time alert when it changes",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for VoiceMoveAlerts {
   async fn init() -> Result<(), String> {
      define_settings();
      match Node::create(PANEL, &face(Watch::Idle))
         .and_then(|node| mount(Slot::AccountActions.name(), &node).map(|mounted| (node, mounted)))
      {
         Ok(button) => BUTTON.with_borrow_mut(|slot| *slot = Some(button)),
         Err(err) => {
            write(
               Level::Info,
               &format!("Voice Move Alerts panel button: {}", err.name()),
            )
         },
      }
      Ok(())
   }

   async fn setting_pressed(key: String) {
      if key == OPEN {
         Controls::open().await;
      }
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      if tag == PANEL && matches!(event, UiEvent::Press) {
         Controls::open().await;
      }
   }

   async fn account_switched(user: u64) {
      reset_account(Some(user));
   }

   async fn gateway_event(tag: u32, payload: &Payload) {
      let user = current_user();
      let watched = SESSION.with_borrow(|session| {
         match session.watch {
            Watch::Armed(channel) if tag == session.revision && session.user == user => {
               Some(channel)
            },
            _ => None,
         }
      });
      let Some(watched) = watched else { return };
      if user.is_none() || payload.author() != user {
         return;
      }
      let channel = match payload.json().get("channel_id") {
         Some(value) if value.kind() == JsonKind::Null => ChannelField::Null,
         Some(value) => {
            value
               .unsigned()
               .map_or(ChannelField::Invalid, ChannelField::Id)
         },
         None => ChannelField::Invalid,
      };
      if let Some(voice) = logic::voice_update(watched, payload.guild(), channel) {
         observe(voice, tag);
      }
   }
}
