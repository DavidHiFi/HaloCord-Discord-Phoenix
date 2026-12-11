mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::{
   messages_handler::Verdict,
   ui_handler::Event,
};
use logic::{
   Rng,
   Style,
};
use sunbird::plugin::{
   commands::{
      Argument,
      Command,
      Outcome,
      Parameter,
      ParameterKind,
      Value,
      declare,
   },
   host::now,
   messages::{
      SendHook,
      hook_send,
   },
   storage,
   types::Place,
   ui::{
      Mounted,
      Shortcut,
      add_shortcut,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "nyaaMode",
      title = "Nyaa mode",
      description = "Turn every message you send into nya speak. The shortcut below turns it off and on for now",
      default = true
   )]
   nyaa_mode: bool,
   #[setting(
      key = "faces",
      title = "Faces",
      description = "Sprinkle cute faces like (>~<) through your messages",
      default = true
   )]
   faces:     bool,
   #[setting(key = "tildes", title = "Tildes", description = "End messages with a cute wave like nyes~", default = true)]
   tildes:    bool,
   #[setting(
      key = "stutter",
      title = "Stutter",
      description = "Sometimes stutter the first word for extra nerves",
      default = false
   )]
   stutter:   bool,
   #[setting(
      key = "names",
      title = "Cute names",
      description = "A message that is only !name or !Atlas becomes a name like Atlas-chan~, even with nya mode off",
      default = true
   )]
   names:     bool,
   #[setting(
      key = "shortcut",
      title = "Toggle shortcut",
      description = "Keys that turn nya mode off and on, with Ctrl or Alt. Empty for none",
      default = "ctrl+alt+n"
   )]
   shortcut:  String,
   #[setting(key = "toasts", title = "Show toasts", description = "Say when the shortcut turns it off or on", default = true)]
   toasts:    bool,
}

impl Options {
   const fn style(&self) -> Style {
      Style { faces: self.faces, tildes: self.tildes, stutter: self.stutter }
   }
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Send,
   Toggle,
   Nyaaa,
}

thread_local! {
   static HOOK: RefCell<Option<SendHook>> = const { RefCell::new(None) };
   static SHORTCUT: RefCell<Option<Mounted>> = const { RefCell::new(None) };
   static COMMAND: RefCell<Option<Command>> = const { RefCell::new(None) };
}

/// Set by the shortcut and kept across restarts, on top of the setting.
const PAUSED: &str = "paused";

fn paused() -> bool {
   storage::get(PAUSED).is_some_and(|json| json == "true")
}

fn bind(text: &str) {
   SHORTCUT.take();
   let Some((key, ctrl, shift, alt)) = logic::shortcut(text) else {
      return;
   };
   match add_shortcut(Hook::Toggle.into(), &Shortcut { key, ctrl, shift, alt }) {
      Ok(mounted) => SHORTCUT.set(Some(mounted)),
      Err(err) => toast(&format!("Nyaaa: shortcut {}", err.name())),
   }
}

struct Nyaaa;

#[sunbird_sdk::plugin(
   name: "Nyaaa",
   tags: Hook,
   settings: Options,
   grants: [messages],
   description: "Tuwns nyur messages into kawaii nya speak wif faces wike (>~<). Send !Atlas fur a name wike Atlas-chan~",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for Nyaaa {
   async fn init() -> Result<(), String> {
      HOOK.set(Some(hook_send(Hook::Send.into())));
      let command = declare(Hook::Nyaaa.into(), "nyaaa", "Send some text in cute nya speak", None, &[Parameter {
         name:        "message".to_owned(),
         description: "The text to nyaaify".to_owned(),
         kind:        ParameterKind::Text,
         required:    true,
      }])
      .map_err(|err| format!("/nyaaa: {err:?}"))?;
      COMMAND.set(Some(command));
      bind(&Options::load().shortcut);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      match key {
         OptionsKey::Shortcut => bind(&settings.shortcut),
         OptionsKey::NyaaMode => {
            storage::delete(PAUSED);
         },
         _ => {},
      }
   }

   async fn ui_event(tag: Hook, event: Event, _place: Place) {
      if matches!((tag, event), (Hook::Toggle, Event::Press)) {
         let now_paused = !paused();
         let _ = storage::set(PAUSED, if now_paused { "true" } else { "false" });
         let options = Options::load();
         if options.toasts {
            let on = options.nyaa_mode && !now_paused;
            toast(if on { "Nyaa mode: On" } else { "Nyaa mode: Off" });
         }
      }
   }

   async fn command_with(_tag: Hook, arguments: Vec<Argument>, _place: Place) -> Outcome {
      let text = arguments
         .into_iter()
         .find_map(|argument| {
            match argument.value {
               Value::Text(text) => Some(text),
               _ => None,
            }
         })
         .unwrap_or_default();
      let out = logic::nyaaify(&text, Options::load().style(), &mut Rng::new(now()));
      if out.trim().is_empty() { Outcome::None } else { Outcome::Send(out) }
   }

   fn send(_tag: Hook, text: String, _place: Place) -> Verdict {
      if text.trim().is_empty() {
         return Verdict::Keep;
      }
      let options = Options::load();
      let mut rng = Rng::new(now());
      if options.names
         && let Some(named) = logic::name(&text, options.faces, &mut rng)
      {
         return Verdict::Replace(named);
      }
      if !options.nyaa_mode || paused() {
         return Verdict::Keep;
      }
      let out = logic::outgoing(&text, options.style(), &mut rng);
      if out == text { Verdict::Keep } else { Verdict::Replace(out) }
   }
}
