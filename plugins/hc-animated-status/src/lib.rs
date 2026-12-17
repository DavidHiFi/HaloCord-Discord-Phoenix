mod logic;
mod page;
mod store;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use hcs_logic::json;
use logic::{
   Kind,
   Order,
   Preset,
   Status,
};
use page::{
   Data,
   Draft,
   Tab,
   Window,
};

use sunbird::plugin::{
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   host::{
      defer,
      now,
      sleep,
   },
   log::{
      Level,
      write,
   },
   settings,
   types::Place,
   ui::{
      Button,
      ButtonStyle,
      Component,
      Icon,
      Mounted,
      Node,
      mount,
      toast,
   },
};
use sunbird_sdk::Slot;

#[derive(sunbird_sdk::Settings)]
pub struct Options {
   #[setting(key = "interval", title = "Seconds per status", description = "Interval between status changes (seconds), from 5 to 300", default = 10.0)]
   seconds:  f64,
   #[setting(
      key = "statuses",
      title = "Statuses",
      description = "JSON array of statuses. The clock button at the top of Discord opens a window to edit them",
      default = "[{\"text\":\"Hey there!\"}]",
      multiline
   )]
   statuses: String,
   #[setting(key = "presets", title = "Presets", description = "JSON array of presets. The same window edits them", default = "[]", multiline)]
   presets:  String,
   #[setting(key = "random", title = "Shuffle", description = "Shuffle status order", default = false)]
   shuffle:  bool,
   #[setting(key = "autoStart", title = "Start by itself", description = "Start automatically when Discord loads", default = false)]
   auto:     bool,
}

impl Options {
   fn wait(&self) -> u32 {
      if self.seconds.is_finite() {
         self.seconds.clamp(f64::from(logic::MIN_SECONDS), f64::from(logic::MAX_SECONDS)) as u32
      } else {
         logic::DEFAULT_SECONDS
      }
   }
}

const HEADER: u32 = 1;
const CYCLE: u32 = 2;
const AUTOSTART: u32 = 3;
const START_DELAY: u32 = 3_000;

struct Running {
   /// Only statuses of this preset, or all of them.
   preset: Option<String>,
   order:  Order,
}

#[derive(Default)]
struct State {
   running: Option<Running>,
   /// Goes up with every start and stop, so an older cycle ends.
   cycle:   u64,
   header:  Option<(Node, Mounted)>,
   window:  Option<Window>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn log(what: &str, err: &str) {
   write(Level::Info, &format!("hc-animated-status: {what}: {err}"));
}

async fn apply(status: &Status) -> bool {
   let held = store::held().await;
   let settings = logic::base64(&logic::encode(status, now(), &held));
   let sent = send(Write {
      method: WriteMethod::Patch,
      path:   "/users/@me/settings-proto/1".to_owned(),
      body:   Some(json::object([("settings", json::string(&settings))])),
   })
   .await;
   match sent {
      Ok(response) if (200..300).contains(&response.status) => true,
      Ok(response) => {
         log("Discord answered", &response.status.to_string());
         false
      },
      Err(err) => {
         log("status", err.name());
         false
      },
   }
}

/// The statuses a run of `preset` shows.
fn within(preset: Option<&String>) -> Vec<Status> {
   let mut list = store::statuses(&Options::load().statuses);
   list.retain(|status| preset.is_none() || status.preset.as_ref() == preset);
   list
}

fn place_button() {
   STATE.with_borrow_mut(|state| {
      let on = state.running.is_some();
      let look = Component::Button(Button {
         label:    if on { "Animated Status: Running" } else { "Animated Status: Stopped" }.to_owned(),
         icon:     Some(Icon::Mana("Clock".to_owned())),
         style:    ButtonStyle::Icon,
         active:   on,
         disabled: false,
      });
      let done = match &state.header {
         Some((node, _)) => node.update(&look),
         None => Node::create(HEADER, &look).and_then(|node| {
            let mounted = mount("title-bar", &node).or_else(|_| mount(Slot::HeaderActions.name(), &node))?;
            state.header = Some((node, mounted));
            Ok(())
         }),
      };
      if let Err(err) = done {
         log("button", err.name());
      }
   });
}

fn draw() {
   let options = Options::load();
   let data = Data {
      statuses: store::statuses(&options.statuses),
      presets: store::presets(&options.presets),
      running: STATE.with_borrow(|state| state.running.as_ref().map(|running| running.preset.clone())),
      options,
   };
   STATE.with_borrow_mut(|state| {
      if let Some(window) = &mut state.window
         && let Err(err) = window.draw(&data)
      {
         log("window", err.name());
      }
   });
}

fn stop() {
   STATE.with_borrow_mut(|state| {
      state.running = None;
      state.cycle += 1;
   });
   place_button();
}

async fn begin(preset: Option<String>) {
   if within(None).is_empty() {
      toast("Add some statuses first!");
      return;
   }
   let list = within(preset.as_ref());
   let Some(first) = list.first() else {
      toast(&format!("No \"{}\" statuses found", preset.unwrap_or_default()));
      return;
   };
   stop();
   let cycle = STATE.with_borrow(|state| state.cycle);
   let applied = apply(first).await;
   if STATE.with_borrow(|state| state.cycle) != cycle {
      return;
   }
   if !applied {
      toast("Couldn't apply the status. Discord did not take it");
      return;
   }
   STATE.with_borrow_mut(|state| {
      state.running = Some(Running { preset, order: Order::new(now()) });
   });
   place_button();
   defer(CYCLE, cycle);
   toast("Animated status started!");
}

/// Shows the next status, or stops when none are left. False once the cycle is over.
async fn step(cycle: u64) -> bool {
   let options = Options::load();
   let next = STATE.with_borrow_mut(|state| {
      let running = state.running.as_mut().filter(|_| state.cycle == cycle)?;
      let list = within(running.preset.as_ref());
      let at = running.order.next(list.len(), options.shuffle);
      Some(list.into_iter().nth(at))
   });
   match next {
      None => false,
      Some(None) => {
         stop();
         draw();
         false
      },
      Some(Some(status)) => {
         apply(&status).await;
         true
      },
   }
}

fn edit(change: impl FnOnce(&mut page::View)) {
   STATE.with_borrow_mut(|state| {
      if let Some(window) = &mut state.window {
         change(&mut window.view);
      }
   });
}

fn view<T>(read: impl FnOnce(&page::View) -> T) -> Option<T> {
   STATE.with_borrow(|state| state.window.as_ref().map(|window| read(&window.view)))
}

fn saved(saved: bool, done: &str) {
   toast(if saved { done } else { "Animated Status could not save that" });
}

fn lists() -> (Vec<Status>, Vec<Preset>) {
   let options = Options::load();
   (store::statuses(&options.statuses), store::presets(&options.presets))
}

fn add() {
   let Some(status) = view(|view| view.draft.status()).flatten() else {
      toast("Please enter some text or an emoji!");
      return;
   };
   let (mut statuses, _) = lists();
   statuses.push(status);
   saved(store::save_statuses(&statuses), "Status added!");
   edit(|view| view.draft = Draft::default());
}

fn save_edit() {
   if let Some((id, name)) = view(|view| view.rename.clone()).flatten() {
      rename(&id, name.trim());
      return;
   }
   let Some((at, draft)) = view(|view| view.edit.clone()).flatten() else {
      return;
   };
   let Some(status) = draft.status() else {
      toast("Please enter some text or an emoji!");
      return;
   };
   let (mut statuses, _) = lists();
   if let Some(old) = statuses.get_mut(at) {
      *old = status;
      saved(store::save_statuses(&statuses), "Status saved!");
   }
   edit(|view| view.edit = None);
}

fn rename(id: &str, name: &str) {
   let (mut statuses, mut presets) = lists();
   if name.is_empty() {
      toast("Please enter a preset name");
      return;
   }
   if presets.iter().any(|preset| preset.name == name && preset.id != id) {
      toast("A preset with this name already exists");
      return;
   }
   if let Some(preset) = presets.iter_mut().find(|preset| preset.id == id) {
      let old = std::mem::replace(&mut preset.name, name.to_owned());
      for status in statuses.iter_mut().filter(|status| status.preset.as_ref() == Some(&old)) {
         status.preset = Some(name.to_owned());
      }
      STATE.with_borrow_mut(|state| {
         if let Some(running) = &mut state.running
            && running.preset.as_ref() == Some(&old)
         {
            running.preset = Some(name.to_owned());
         }
      });
      let kept = store::save_presets(&presets) && store::save_statuses(&statuses);
      saved(kept, &format!("Preset renamed to \"{name}\""));
   }
   edit(|view| view.rename = None);
}

fn create() {
   let name = view(|view| view.name.trim().to_owned()).unwrap_or_default();
   let (name, emoji) = logic::parse_emoji(&name);
   let (_, mut presets) = lists();
   if name.is_empty() {
      toast("Please enter a preset name");
      return;
   }
   if presets.iter().any(|preset| preset.name == name) {
      toast("A preset with this name already exists");
      return;
   }
   let done = format!("Preset \"{name}\" created! Add statuses to it in the Statuses tab.");
   presets.push(Preset { id: now().to_string(), name, emoji });
   saved(store::save_presets(&presets), &done);
   edit(|view| view.name.clear());
}

fn delete_status(at: usize) {
   let (mut statuses, _) = lists();
   if at < statuses.len() {
      statuses.remove(at);
      saved(store::save_statuses(&statuses), "Status deleted");
   }
   edit(|view| view.edit = None);
}

async fn preset_pressed(at: usize, act: u32) {
   let (mut statuses, mut presets) = lists();
   let Some(preset) = presets.get(at).cloned() else {
      return;
   };
   let running = STATE.with_borrow(|state| state.running.as_ref().is_some_and(|running| running.preset.as_ref() == Some(&preset.name)));
   match act {
      page::EXPAND => edit(|view| {
         let open = view.expanded.as_ref() == Some(&preset.id);
         view.expanded = (!open).then(|| preset.id.clone());
      }),
      page::PLAY if running => {
         stop();
         edit(|view| view.filter = None);
      },
      page::PLAY => {
         if within(Some(&preset.name)).is_empty() {
            toast(&format!("No statuses in \"{}\". Add some in the Statuses tab!", preset.name));
            return;
         }
         edit(|view| view.filter = Some(preset.name.clone()));
         begin(Some(preset.name)).await;
      },
      page::EDIT => edit(|view| view.rename = Some((preset.id.clone(), preset.name.clone()))),
      page::DELETE => {
         if running {
            stop();
         }
         presets.remove(at);
         let mut freed = 0;
         for status in statuses.iter_mut().filter(|status| status.preset.as_ref() == Some(&preset.name)) {
            status.preset = None;
            freed += 1;
         }
         let kept = store::save_presets(&presets) && store::save_statuses(&statuses);
         let word = if freed == 1 { "status" } else { "statuses" };
         saved(kept, &format!("Preset \"{}\" deleted ({freed} {word} unassigned)", preset.name));
         edit(|view| {
            if view.filter.as_ref() == Some(&preset.name) {
               view.filter = None;
            }
         });
      },
      _ => {},
   }
}

fn pick_kind(tag: u32) {
   let pick = |base: u32| tag.checked_sub(base).and_then(|at| Kind::ALL.get(at as usize)).copied();
   if let Some(kind) = pick(page::KINDS) {
      edit(|view| view.draft.kind = kind);
   } else if let Some(kind) = pick(page::EDIT_KINDS) {
      edit(|view| {
         if let Some((_, draft)) = &mut view.edit {
            draft.kind = kind;
         }
      });
   }
}

async fn pressed(tag: u32) {
   match tag {
      page::CLOSE => {
         STATE.with_borrow_mut(|state| state.window = None);
         return;
      },
      page::ADD => add(),
      page::UNFILTER => {
         edit(|view| view.filter = None);
         stop();
      },
      page::RUN if STATE.with_borrow(|state| state.running.is_some()) => stop(),
      page::RUN => begin(view(|view| view.filter.clone()).flatten()).await,
      page::SAVE => save_edit(),
      page::CANCEL => edit(|view| {
         view.edit = None;
         view.rename = None;
      }),
      page::CREATE => create(),
      page::CLEAR => {
         stop();
         saved(store::save_statuses(&[]), "All statuses cleared");
      },
      tag if tag >= page::PRESETS => {
         if let Some((at, act)) = page::at(page::PRESETS, tag) {
            preset_pressed(at, act).await;
         }
      },
      tag if tag >= page::STATUSES => match page::at(page::STATUSES, tag) {
         Some((at, page::EDIT)) => {
            let (statuses, _) = lists();
            let draft = statuses.get(at).map(|status| (at, Draft::of(status)));
            edit(|view| view.edit = draft);
         },
         Some((at, page::DELETE)) => delete_status(at),
         _ => {},
      },
      tag => pick_kind(tag),
   }
   draw();
}

/// Keeps what is typed. Only the preview is drawn again, so the field keeps its cursor.
fn typed(tag: u32, value: String) {
   match tag {
      page::TABS => {
         if let Some(tab) = Tab::read(&value) {
            edit(|view| {
               view.tab = tab;
               view.edit = None;
               view.rename = None;
            });
            draw();
         }
         return;
      },
      page::INTERVAL => {
         let whole = value.trim().bytes().all(|byte| byte.is_ascii_digit());
         if value.trim().is_empty() || !whole || value.trim().len() > 1 {
            settings::set("interval", &settings::Value::Number(f64::from(logic::parse_interval(&value))));
         }
         return;
      },
      _ => {},
   }
   edit(|view| match tag {
      page::TEXT => view.draft.text = value,
      page::PRESET => view.draft.preset = value,
      page::NAME => view.name = value,
      page::EDIT_TEXT | page::EDIT_PRESET => {
         if let Some((_, draft)) = &mut view.edit {
            *(if tag == page::EDIT_TEXT { &mut draft.text } else { &mut draft.preset }) = value;
         }
      },
      page::RENAMED => {
         if let Some((_, name)) = &mut view.rename {
            *name = value;
         }
      },
      _ => {},
   });
   if tag == page::TEXT || tag == page::EDIT_TEXT {
      STATE.with_borrow_mut(|state| {
         if let Some(window) = &mut state.window
            && let Err(err) = window.redraw_preview()
         {
            log("preview", err.name());
         }
      });
   }
}

struct AnimatedStatus;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [discord_write, gateway],
   enabled: false,
   warning: "Changes your custom status every few seconds, which everyone can see",
   description: "Cycles your custom status through the statuses and presets you write",
   version: "0.1.2",
   author: "DavidHiFi",
)]
impl Plugin for AnimatedStatus {
   async fn init() -> Result<(), String> {
      place_button();
      if Options::load().auto {
         defer(AUTOSTART, 0);
      }
      Ok(())
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      match event {
         UiEvent::Press if tag == HEADER => {
            let me = store::me().await;
            match page::open(me) {
               Ok(window) => {
                  STATE.with_borrow_mut(|state| state.window = Some(window));
                  draw();
               },
               Err(err) => toast(&format!("Animated Status could not open its window ({})", err.name())),
            }
         },
         UiEvent::Press => pressed(tag).await,
         UiEvent::Submit(_) if tag == page::TEXT => pressed(page::ADD).await,
         UiEvent::Submit(_) if tag == page::NAME => pressed(page::CREATE).await,
         UiEvent::Submit(_) if tag == page::EDIT_TEXT || tag == page::RENAMED => pressed(page::SAVE).await,
         UiEvent::Submit(_) if tag == page::INTERVAL => draw(),
         UiEvent::Input(value) => typed(tag, value),
         UiEvent::Toggled(on) if tag == page::SHUFFLE => {
            settings::set("random", &settings::Value::Switch(on));
         },
         UiEvent::Toggled(on) if tag == page::AUTO => {
            settings::set("autoStart", &settings::Value::Switch(on));
         },
         UiEvent::Dismissed if page::is_root(tag) => STATE.with_borrow_mut(|state| state.window = None),
         _ => {},
      }
   }

   async fn deferred(tag: u32, cycle: u64) {
      if tag == AUTOSTART {
         sleep(START_DELAY).await;
         if STATE.with_borrow(|state| state.cycle == 0) {
            begin(None).await;
         }
         return;
      }
      loop {
         sleep(Options::load().wait() * 1000).await;
         if !step(cycle).await {
            return;
         }
      }
   }
}
