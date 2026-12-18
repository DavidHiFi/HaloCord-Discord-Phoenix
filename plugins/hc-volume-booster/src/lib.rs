//! Volume Booster (HaloCord's VolumeBooster, after Sunbird's own volume-booster by bilgi42):
//! the User Volume slider in a person's menu goes to 400% instead of 200%, and the person's menu
//! gets HaloCord's "Reset volume" row, which puts their User Volume back to 100%.
//!
//! It holds Sunbird's `volume-boost` switch while it runs. Discord still saves at most 200%, so
//! Sunbird keeps anything past that itself and plays it as a per-person gain. A Sunbird without
//! that switch answers `not-found-in-this-build`, and the plugin says it needs the newer Sunbird
//! build instead of failing. HaloCord's 1000% top, the Stream Volume boost and the reset button
//! beside the slider need loader work (see the fidelity table).

use std::cell::RefCell;

use sunbird::plugin::{
   host::current_user,
   log::{
      Level,
      write,
   },
   tweaks::{
      Held,
      take,
   },
   ui::{
      Action,
      Choice,
      MenuAction,
      MenuTarget,
      UiError,
      add_menu_action,
   },
   voice::set_local_volume,
};

/// Sunbird's switch name, spelled out so this builds against an SDK that does not list it yet.
const TWEAK: &str = "volume-boost";
/// HaloCord's reset value for User Volume.
const DEFAULT_VOLUME: u32 = 100;

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Row {
   Reset,
}

#[derive(Default)]
struct State {
   held: Option<Held>,
   rows: Vec<Action>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

struct VolumeBooster;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [voice],
   tags: Row,
   enabled: false,
   description: "Volume Booster: the User Volume slider goes to 400%, with a Reset volume row",
   version: "0.2.0",
   author: "HaloCord (from HaloCord's VolumeBooster, after Vencord's by Nuckyz)",
)]
impl Plugin for VolumeBooster {
   async fn init() -> Result<(), String> {
      let held = match take(TWEAK) {
         Ok(held) => Some(held),
         Err(err) => {
            let why = if matches!(err, UiError::NotFoundInThisBuild) {
               "needs the newer Sunbird build".to_owned()
            } else {
               format!("Sunbird refused it ({})", err.name())
            };
            write(
               Level::Warn,
               &format!("volume-booster: User Volume stays at 200%: {why}"),
            );
            None
         },
      };
      let row = MenuAction {
         row:         Choice { label: "Reset volume".to_owned(), icon: None, danger: false },
         priority:    0,
         conditional: true,
         children:    Vec::new(),
      };
      let mut rows = Vec::new();
      match add_menu_action(Row::Reset.into(), MenuTarget::User, &row) {
         Ok(placed) => rows.push(placed),
         Err(err) => write(
            Level::Warn,
            &format!("volume-booster: no Reset volume row here ({})", err.name()),
         ),
      }
      STATE.with_borrow_mut(|state| {
         state.held = held;
         state.rows = rows;
      });
      Ok(())
   }

   fn menu_action_visible(_tag: Row, _target: MenuTarget, id: u64) -> bool {
      // Discord shows no User Volume slider on yourself, so there is nothing to reset.
      current_user().is_none_or(|me| me != id)
   }

   async fn menu_action(_tag: Row, _child: Option<u32>, _target: MenuTarget, id: u64) {
      if let Err(err) = set_local_volume(id, DEFAULT_VOLUME).await {
         write(Level::Warn, &format!("volume-booster: reset failed ({err:?})"));
      }
   }
}
