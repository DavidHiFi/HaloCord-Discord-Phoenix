mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
   host::current_user,
   log::{
      Level,
      write,
   },
   types::{
      Icon,
      Place,
   },
   ui::{
      Action,
      Button,
      ButtonStyle,
      Choice,
      Component,
      MenuAction,
      MenuTarget,
      Mounted,
      Node,
      add_menu_action,
      mount,
      toast,
   },
   voice,
};
use sunbird_sdk::Slot;

const SOLO: u32 = 1;
const STOP: u32 = 2;
/// The account row button.
const PRESS: u32 = 3;
const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 14v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="13" width="4" height="7" rx="1"/><rect x="17" y="13" width="4" height="7" rx="1"/></svg>"#;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showButton",
      title = "Button by your name",
      description = "A switch beside your mute and deafen buttons that stops soloing",
      default = true
   )]
   button: bool,
}

thread_local! {
   /// Who is soloed now, if anyone.
   static SOLOED: Cell<Option<u64>> = const { Cell::new(None) };
   static ROWS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
   static BUTTON: RefCell<Option<(Node, Mounted)>> = const { RefCell::new(None) };
}

fn look(on: bool) -> Component {
   Component::Button(Button {
      label:    if on { "Stop solo audio" } else { "Solo Audio" }.to_owned(),
      icon:     Some(Icon::Svg(ICON.to_owned())),
      style:    ButtonStyle::Icon,
      active:   on,
      disabled: false,
   })
}

fn refresh() {
   let look = look(SOLOED.get().is_some());
   BUTTON.with_borrow(|button| {
      if let Some((node, _)) = button {
         let _ = node.update(&look);
      }
   });
}

fn sync_button(show: bool) {
   let placed = show
      .then(|| {
         Node::create(PRESS, &look(SOLOED.get().is_some()))
            .and_then(|node| {
               mount(Slot::AccountActions.name(), &node).map(|mounted| (node, mounted))
            })
            .inspect_err(|err| {
               write(Level::Info, &format!("hc-solo-audio: no button: {}", err.name()));
            })
            .ok()
      })
      .flatten();
   BUTTON.with_borrow_mut(|button| *button = placed);
}

fn row(tag: u32, label: &str) -> Option<Action> {
   add_menu_action(tag, MenuTarget::User, &MenuAction {
      row:         Choice {
         label:  label.to_owned(),
         icon:   None,
         danger: false,
      },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   })
   .inspect_err(|err| write(Level::Info, &format!("hc-solo-audio: no menu row: {}", err.name())))
   .ok()
}

fn failed(err: &voice::VoiceError) {
   let note = match err {
      voice::VoiceError::NotConnected => "Solo Audio: join a voice channel first",
      voice::VoiceError::NotOnThisPlatform => "Solo Audio works in the desktop app only",
      _ => "Solo Audio: the voice engine said no",
   };
   toast(note);
}

struct SoloAudio;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [voice],
   description: "Adds Solo on people in your voice channel, which mutes everyone else for you only",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for SoloAudio {
   async fn init() -> Result<(), String> {
      let rows = [row(SOLO, "Solo"), row(STOP, "Stop solo")].into_iter().flatten().collect();
      ROWS.with_borrow_mut(|held| *held = rows);
      sync_button(Options::load().button);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::Button) {
         sync_button(options.button);
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag != PRESS || !matches!(event, Event::Press) {
         return;
      }
      if SOLOED.get().is_none() {
         toast("Solo Audio: right-click someone in your voice channel and pick Solo");
         return;
      }
      match voice::solo(None).await {
         Ok(changed) => toast(&logic::stop_note(changed.len())),
         Err(err) => failed(&err),
      }
      SOLOED.set(None);
      refresh();
   }

   fn menu_action_visible(tag: u32, _target: MenuTarget, id: u64) -> bool {
      let soloed = SOLOED.get();
      if tag == SOLO { soloed != Some(id) && current_user() != Some(id) } else { soloed.is_some() }
   }

   async fn menu_action(tag: u32, _child: Option<u32>, _target: MenuTarget, id: u64) {
      if tag == STOP {
         match voice::solo(None).await {
            Ok(changed) => toast(&logic::stop_note(changed.len())),
            Err(err) => failed(&err),
         }
         SOLOED.set(None);
         refresh();
         return;
      }
      if SOLOED.get().is_some() {
         let _ = voice::solo(None).await;
      }
      match voice::solo(Some(id)).await {
         Ok(changed) => {
            SOLOED.set(Some(id));
            toast(&logic::solo_note(changed.len()));
         },
         Err(err) => {
            SOLOED.set(None);
            failed(&err);
         },
      }
      refresh();
   }
}
