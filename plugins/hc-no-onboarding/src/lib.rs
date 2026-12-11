mod logic;

use std::cell::RefCell;

use hcs_logic::json;
use logic::{
   Answers,
   Dice,
   Prompt,
};
use sunbird::plugin::{
   discord::get,
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::now,
   json::Value,
   log::{
      Level,
      write,
   },
   ui::{
      Action,
      Choice,
      MenuAction,
      MenuTarget,
      add_menu_action,
      toast,
   },
};

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Mode {
   #[choice(value = "random", label = "Every question, a random answer")]
   Random,
   #[choice(value = "required", label = "Only required questions, the last answer")]
   Required,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "onJoin",
      title = "Answer when you join",
      description = "Answer a server's join questions as soon as you join it",
      default = true
   )]
   on_join:   bool,
   #[setting(
      key = "menuRow",
      title = "Row on server menus",
      description = "Add a row to a server's right-click menu that answers its join questions",
      default = true
   )]
   menu_row:  bool,
   #[setting(
      key = "answers",
      title = "How to answer",
      description = "Answer every question at random, or only the required ones with their last option",
      default = Mode::Random
   )]
   answers:   Mode,
   #[setting(
      key = "toast",
      title = "Say when done",
      description = "Show a short note after the questions are answered",
      default = true
   )]
   toast:     bool,
   #[setting(
      key = "joinWindow",
      title = "Join window (seconds)",
      description = "A server counts as just joined when you joined it within this many seconds",
      default = 120.0
   )]
   window:    f64,
}

impl Options {
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped"
   )]
   fn window_ms(&self) -> u64 {
      if self.window.is_finite() { (self.window.clamp(10.0, 3_600.0) * 1000.0) as u64 } else { 120_000 }
   }
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Joined,
   Row,
}

#[derive(Default)]
struct State {
   joins: Option<Subscription>,
   row:   Option<Action>,
   done:  Vec<u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn prompts(onboarding: &Value) -> Vec<Prompt> {
   let Some(list) = onboarding.get("prompts") else {
      return Vec::new();
   };
   list
      .items()
      .iter()
      .filter_map(|prompt| {
         let options = prompt.get("options").map(|options| options.items()).unwrap_or_default();
         Some(Prompt {
            id:       prompt.get("id")?.text()?,
            required: prompt.get("required").and_then(|flag| flag.boolean()).unwrap_or(false),
            options:  options.iter().filter_map(|option| option.get("id")?.text()).collect(),
         })
      })
      .collect()
}

fn seen_map(ids: &[String], at: u64) -> String {
   json::object(ids.iter().map(|id| (id.as_str(), at.to_string())))
}

async fn answer(guild: u64) -> Result<usize, String> {
   let response = get(format!("/guilds/{guild}/onboarding")).await.map_err(|err| err.name())?;
   if response.status != 200 {
      return Err(format!("HTTP {}", response.status));
   }
   let onboarding = Value::parse(&response.body).ok_or("an unreadable answer")?;
   let list = prompts(&onboarding);
   if list.is_empty() {
      return Ok(0);
   }
   let mode = match Options::load().answers {
      Mode::Random => Answers::Random,
      Mode::Required => Answers::RequiredLast,
   };
   let reply = logic::reply(&list, mode, &mut Dice::new(now() ^ guild));
   let at = now() / 1000;
   let body = json::object([
      ("onboarding_responses", json::array(reply.responses.iter().map(|id| json::string(id)))),
      ("onboarding_prompts_seen", seen_map(&reply.prompts_seen, at)),
      ("onboarding_responses_seen", seen_map(&reply.responses_seen, at)),
   ]);
   let sent = send(Write {
      method: WriteMethod::Post,
      path:   format!("/guilds/{guild}/onboarding-responses"),
      body:   Some(body),
   })
   .await
   .map_err(|err| err.name())?;
   if (200..300).contains(&sent.status) {
      Ok(reply.prompts_seen.len())
   } else {
      Err(format!("HTTP {}", sent.status))
   }
}

async fn run(guild: u64, asked: bool) {
   let result = answer(guild).await;
   let show = asked || Options::load().toast;
   match result {
      Ok(0) if asked => toast("This server has no join questions."),
      Ok(0) => {},
      Ok(count) => {
         STATE.with_borrow_mut(|state| state.done.push(guild));
         if show {
            toast(&format!("Answered {count} join questions."));
         }
      },
      Err(note) => {
         write(Level::Info, &format!("hc-no-onboarding: {note}"));
         if show {
            toast(&format!("Could not answer the join questions ({note})."));
         }
      },
   }
}

fn place(options: &Options) {
   let joins = options.on_join.then(|| {
      let filter = Filter {
         channel: None,
         guild:   None,
         author:  None,
      };
      subscribe(Hook::Joined.into(), "GUILD_CREATE", filter)
         .map_err(|err| write(Level::Info, &format!("hc-no-onboarding: no GUILD_CREATE ({})", err.name())))
         .ok()
   });
   let row = options.menu_row.then(|| {
      let row = MenuAction {
         row:         Choice { label: "Answer join questions".to_owned(), icon: None, danger: false },
         priority:    0,
         conditional: false,
         children:    Vec::new(),
      };
      add_menu_action(Hook::Row.into(), MenuTarget::Guild, &row).ok()
   });
   STATE.with_borrow_mut(|state| {
      state.joins = joins.flatten();
      state.row = row.flatten();
   });
}

struct NoOnboarding;

#[sunbird_sdk::plugin(
   tags: Hook,
   settings: Options,
   grants: [gateway, discord_read, discord_write],
   description: "Answers a server's join questions for you, so you go straight to its channels",
   warning: "Sends answers to a server's join questions for you, which can give you roles there",
   version: "0.1.0",
   author: "HaloCord (from TestCord's NoOnboarding by omaw and Glitch)",
   enabled: false,
)]
impl Plugin for NoOnboarding {
   async fn init() -> Result<(), String> {
      place(&Options::load());
      Ok(())
   }

   async fn gateway_event(_tag: Hook, payload: &Payload) {
      let guild = payload.json();
      if guild.get("unavailable").and_then(|flag| flag.boolean()).unwrap_or(false) {
         return;
      }
      let Some(id) = guild.get("id").and_then(|id| id.text()).and_then(|id| id.parse::<u64>().ok()) else {
         return;
      };
      let joined = guild.get("joined_at").and_then(|at| at.text());
      if !logic::fresh_join(joined.as_deref(), now(), Options::load().window_ms()) {
         return;
      }
      if STATE.with_borrow(|state| state.done.contains(&id)) {
         return;
      }
      run(id, false).await;
   }

   async fn menu_action(_tag: Hook, _child: Option<u32>, target: MenuTarget, id: u64) {
      if matches!(target, MenuTarget::Guild) {
         run(id, true).await;
      }
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      place(&options);
   }
}
