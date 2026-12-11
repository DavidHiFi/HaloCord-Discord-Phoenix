mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event;
use logic::Saved;
use sunbird::plugin::{
   discord::get,
   discord_write::{
      Write,
      WriteMethod,
      command,
      send,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   storage,
   types::{
      Icon,
      Place,
   },
   ui::{
      Button,
      ButtonStyle,
      Component,
      Mounted,
      Node,
      mount,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "micLoopbackButton",
      title = "Mic test button",
      description = "A button in the account row that plays your mic back to you, without opening \
                     settings",
      default = true
   )]
   mic_button:   bool,
   #[setting(
      key = "deafenWhileTesting",
      title = "Deafen during a call",
      description = "While testing in a call, deafen so you only hear yourself, and undeafen after",
      default = true
   )]
   deafen:       bool,
   #[setting(
      key = "offTheRadarButton",
      title = "Off the radar button",
      description = "A button in the account row that sets you away and hides your game, then \
                     puts both back",
      default = true
   )]
   radar_button: bool,
   #[setting(
      key = "radarStatus",
      title = "Off the radar status",
      description = "The status Off the radar sets: online, idle, dnd or invisible",
      default = "idle"
   )]
   radar_status: String,
   #[setting(
      key = "radarHidesGame",
      title = "Hide your game",
      description = "Off the radar also stops showing the game you play",
      default = true
   )]
   hide_game:    bool,
   #[setting(
      key = "toasts",
      title = "Say when it changes",
      description = "Show a short note when a button turns on or off",
      default = true
   )]
   toasts:       bool,
}

const MIC: u32 = 1;
const RADAR: u32 = 2;
const SAVED: &str = "offTheRadar";
const MIC_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 14a3 3 0 0 0 3-3V5a3 3 0 0 0-6 0v6a3 3 0 0 0 3 3zm5.3-3a5.3 5.3 0 0 1-10.6 0H5a7 7 0 0 0 6 6.9V21h2v-3.1A7 7 0 0 0 19 11z"/></svg>"#;
const RADAR_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 7a5 5 0 0 1 5 5c0 .6-.1 1.3-.4 1.8l2.9 2.9A11.8 11.8 0 0 0 23 12 11.8 11.8 0 0 0 8.2 6.4l2.2 2.2c.5-.3 1.1-.4 1.6-.4zM2 4.3l2.7 2.7A11.8 11.8 0 0 0 1 12a11.8 11.8 0 0 0 15.4 6.7l.4.4 2.9 2.9 1.3-1.3L3.3 3zm5.5 5.5 1.6 1.6-.1.6a3 3 0 0 0 3 3l.6-.1 1.6 1.6A5 5 0 0 1 7 12c0-.8.2-1.5.5-2.2zm4.3-.8L15 12.2V12a3 3 0 0 0-3-3z"/></svg>"#;

#[derive(Default)]
struct State {
   mic:         Option<(Node, Mounted)>,
   radar:       Option<(Node, Mounted)>,
   /// The mic test runs.
   testing:     bool,
   /// The mic test deafened you, so stopping it undeafens.
   deafened:    bool,
   /// Which `set_mic_test` argument shape worked.
   mic_shape:   Option<usize>,
   /// Off the radar is on, with what it changed.
   radar_saved: Option<Saved>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn note(text: &str) {
   if Options::load().toasts {
      toast(text);
   }
}

fn button(label: &str, svg: &str, active: bool) -> Component {
   Component::Button(Button {
      label: label.to_owned(),
      icon: Some(Icon::Svg(svg.to_owned())),
      style: ButtonStyle::Icon,
      active,
      disabled: false,
   })
}

fn mic_button() -> Component {
   let on = STATE.with_borrow(|state| state.testing);
   button(if on { "Stop mic test" } else { "Mic test" }, MIC_SVG, on)
}

fn radar_button() -> Component {
   let on = STATE.with_borrow(|state| state.radar_saved.is_some());
   button(
      if on {
         "Off the radar (on)"
      } else {
         "Off the radar (off)"
      },
      RADAR_SVG,
      on,
   )
}

fn place(tag: u32, show: bool, look: &Component) -> Option<(Node, Mounted)> {
   if !show {
      return None;
   }
   Node::create(tag, look)
      .and_then(|node| {
         mount(sunbird_sdk::Slot::AccountActions.name(), &node).map(|mounted| (node, mounted))
      })
      .inspect_err(|err| write(Level::Info, &format!("account row: {}", err.name())))
      .ok()
}

fn place_buttons(options: &Options) {
   STATE.with_borrow_mut(|state| {
      state.mic = None;
      state.radar = None;
   });
   let mic = place(MIC, options.mic_button, &mic_button());
   let radar = place(RADAR, options.radar_button, &radar_button());
   STATE.with_borrow_mut(|state| {
      state.mic = mic;
      state.radar = radar;
   });
}

fn redraw() {
   let (mic, radar) = (mic_button(), radar_button());
   STATE.with_borrow(|state| {
      if let Some((node, _)) = &state.mic {
         let _ = node.update(&mic);
      }
      if let Some((node, _)) = &state.radar {
         let _ = node.update(&radar);
      }
   });
}

/// The first value under any of `keys`, searching nested objects.
fn find(value: &Value, keys: &[&str]) -> Option<Value> {
   for key in keys {
      if let Some(hit) = value.get(key) {
         return Some(hit);
      }
   }
   value
      .entries()
      .iter()
      .find_map(|(_, inner)| find(inner, keys))
}

/// Whether you sit in a call, and whether you are deafened, from Discord's own
/// voice state.
async fn voice() -> (bool, bool) {
   let Some(state) = command("voice_state".to_owned(), "{}".to_owned())
      .await
      .ok()
      .and_then(|text| Value::parse(&text))
   else {
      return (false, false);
   };
   let in_call = find(&state, &["channel_id", "channel"]).is_some_and(|channel| {
      channel.unsigned().is_some()
         || channel.text().is_some_and(|text| !text.is_empty())
         || channel.get("id").is_some()
   });
   let deaf = find(&state, &["self_deaf", "deaf", "deafened"])
      .and_then(|deaf| deaf.boolean())
      .unwrap_or(false);
   (in_call, deaf)
}

async fn set_mic_test(on: bool) -> bool {
   let worked = STATE.with_borrow(|state| state.mic_shape);
   for (shape, args) in logic::mic_args(on, worked) {
      match command("set_mic_test".to_owned(), args).await {
         Ok(_) => {
            STATE.with_borrow_mut(|state| state.mic_shape = Some(shape));
            return true;
         },
         Err(err) => write(Level::Info, &format!("set_mic_test shape {shape}: {err}")),
      }
   }
   false
}

async fn toggle_deaf() -> bool {
   command("toggle_self_deaf".to_owned(), "{}".to_owned())
      .await
      .inspect_err(|err| write(Level::Warn, &format!("toggle_self_deaf: {err}")))
      .is_ok()
}

async fn mic_toggle() {
   if STATE.with_borrow(|state| state.testing) {
      set_mic_test(false).await;
      let deafened = STATE.with_borrow(|state| state.deafened);
      if deafened && voice().await.1 {
         toggle_deaf().await;
      }
      STATE.with_borrow_mut(|state| {
         state.testing = false;
         state.deafened = false;
      });
      note("Mic test off");
   } else {
      if !set_mic_test(true).await {
         toast("Couldn't start the mic test");
         return;
      }
      let (in_call, deaf) = voice().await;
      let deafen =
         logic::deafen_for_test(Options::load().deafen, in_call, deaf) && toggle_deaf().await;
      STATE.with_borrow_mut(|state| {
         state.testing = true;
         state.deafened = deafen;
      });
      note("Mic test on: you hear your own mic");
   }
   redraw();
}

async fn patch_settings(body: String) -> Result<(), String> {
   let reply = send(Write {
      method: WriteMethod::Patch,
      path:   "/users/@me/settings".to_owned(),
      body:   Some(body),
   })
   .await
   .map_err(|err| err.name().to_owned())?;
   if (200..300).contains(&reply.status) {
      Ok(())
   } else {
      Err(format!("status {}", reply.status))
   }
}

async fn current() -> Saved {
   let settings = match get("/users/@me/settings".to_owned()).await {
      Ok(reply) if reply.status == 200 => Value::parse(&reply.body),
      _ => None,
   };
   Saved {
      status:    settings
         .as_ref()
         .and_then(|json| json.get("status"))
         .and_then(|status| status.text()),
      show_game: settings
         .as_ref()
         .and_then(|json| json.get("show_current_game"))
         .and_then(|show| show.boolean()),
   }
}

fn remember(saved: Option<&Saved>) {
   match saved {
      Some(saved) => {
         if let Err(err) = storage::set(SAVED, &logic::saved_json(saved)) {
            write(
               Level::Warn,
               &format!("could not save Off the radar: {err:?}"),
            );
         }
      },
      None => storage::delete(SAVED),
   }
}

fn recall() -> Option<Saved> {
   let json = Value::parse(&storage::get(SAVED)?)?;
   Some(Saved {
      status:    json.get("status").and_then(|status| status.text()),
      show_game: json.get("showGame").and_then(|show| show.boolean()),
   })
}

async fn radar_toggle() {
   let options = Options::load();
   let saved = STATE.with_borrow(|state| state.radar_saved.clone());
   let result = if let Some(saved) = saved {
      let result = match logic::restore_body(&saved) {
         Some(body) => patch_settings(body).await,
         None => Ok(()),
      };
      if result.is_ok() {
         STATE.with_borrow_mut(|state| state.radar_saved = None);
         remember(None);
         note("Off the radar off: status and game put back");
      }
      result
   } else {
      let mut before = current().await;
      if !options.hide_game {
         before.show_game = None;
      }
      let result =
         patch_settings(logic::radar_body(&options.radar_status, options.hide_game)).await;
      if result.is_ok() {
         remember(Some(&before));
         STATE.with_borrow_mut(|state| state.radar_saved = Some(before));
         note("Off the radar on");
      }
      result
   };
   if let Err(err) = result {
      write(Level::Warn, &format!("Off the radar: {err}"));
      toast("Off the radar couldn't change your settings");
   }
   redraw();
}

struct BetterUserTools;

#[sunbird_sdk::plugin(
   name: "Better User Tools",
   platform: "desktop",
   settings: Options,
   grants: [discord_read, discord_write],
   description: "Adds a mic test button and an Off the radar button to the account row. Off the radar changes the status others see",
   version: "0.1.0",
   author: "SickoHours",
   enabled: false,
)]
impl Plugin for BetterUserTools {
   async fn init() -> Result<(), String> {
      let saved = recall();
      STATE.with_borrow_mut(|state| state.radar_saved = saved);
      place_buttons(&Options::load());
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::MicButton | OptionsKey::RadarButton) {
         place_buttons(&options);
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if !matches!(event, Event::Press) || BUSY.replace(true) {
         return;
      }
      match tag {
         MIC => mic_toggle().await,
         RADAR => radar_toggle().await,
         _ => {},
      }
      BUSY.set(false);
   }
}
