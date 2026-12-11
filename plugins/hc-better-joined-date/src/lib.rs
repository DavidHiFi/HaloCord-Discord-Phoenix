mod logic;

use std::cell::RefCell;

use logic::Clock;
use sunbird::plugin::{
   host::{
      local_offset,
      now,
   },
   ui::{
      Action,
      Choice,
      MenuAction,
      MenuTarget,
      add_menu_action,
      choose,
      copy,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "menuRow",
      title = "Row on a person's menu",
      description = "Show when someone's account was made from their right-click menu",
      default = true
   )]
   menu_row:  bool,
   #[setting(
      key = "menuLabel",
      title = "Menu row label",
      description = "The text of that row",
      default = "Account created"
   )]
   label:     String,
   #[setting(
      key = "otherRows",
      title = "Also on servers and channels",
      description = "Add the same row to server and channel menus, to see when they were made",
      default = false
   )]
   others:    bool,
   #[setting(
      key = "hours24",
      title = "24-hour clock",
      description = "Write the time as 16:05 instead of 4:05 pm",
      default = false
   )]
   hours24:   bool,
   #[setting(
      key = "seconds",
      title = "Show seconds",
      description = "Add the seconds to the time",
      default = true
   )]
   seconds:   bool,
   #[setting(
      key = "weekday",
      title = "Show the weekday",
      description = "Start the date with the day of the week",
      default = false
   )]
   weekday:   bool,
   #[setting(
      key = "copyButton",
      title = "Copy button",
      description = "Offer a button that copies the line",
      default = true
   )]
   copy:      bool,
}

const ROW: u32 = 1;
const COPY: u32 = 0;

thread_local! {
   static ROWS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
}

fn place_rows(options: &Options) {
   let mut rows = Vec::new();
   if options.menu_row {
      let row = MenuAction {
         row:         Choice { label: options.label.clone(), icon: None, danger: false },
         priority:    0,
         conditional: false,
         children:    Vec::new(),
      };
      let targets: &[MenuTarget] = if options.others {
         &[MenuTarget::User, MenuTarget::Guild, MenuTarget::Channel]
      } else {
         &[MenuTarget::User]
      };
      rows.extend(targets.iter().filter_map(|target| add_menu_action(ROW, *target, &row).ok()));
   }
   ROWS.with_borrow_mut(|held| *held = rows);
}

const fn title(target: MenuTarget) -> &'static str {
   match target {
      MenuTarget::User => "Account created",
      MenuTarget::Guild => "Server created",
      MenuTarget::Channel => "Channel created",
   }
}

async fn show(target: MenuTarget, id: u64) {
   let options = Options::load();
   let clock = Clock {
      hours24: options.hours24,
      seconds: options.seconds,
      weekday: options.weekday,
   };
   let offset = local_offset(logic::created(id)).unwrap_or(0);
   let text = logic::line(id, now(), i64::from(offset), clock).replacen(
      "Account created",
      title(target),
      1,
   );
   let mut buttons = Vec::new();
   if options.copy {
      buttons.push(Choice { label: "Copy".to_owned(), icon: None, danger: false });
   }
   buttons.push(Choice { label: "Close".to_owned(), icon: None, danger: false });
   let picked = choose(Some(title(target).to_owned()), Some(text.clone()), buttons).await;
   if options.copy && picked == Some(COPY) {
      copy(&text);
      toast("Copied");
   }
}

struct BetterJoinedDate;

#[sunbird_sdk::plugin(
   name: "Better Joined Date",
   settings: Options,
   grants: [],
   description: "Shows the exact day and time someone's account was made, and how many days ago",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for BetterJoinedDate {
   async fn init() -> Result<(), String> {
      place_rows(&Options::load());
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::MenuRow | OptionsKey::Label | OptionsKey::Others) {
         place_rows(&settings);
      }
   }

   async fn menu_action(_tag: u32, _child: Option<u32>, target: MenuTarget, id: u64) {
      show(target, id).await;
   }
}
