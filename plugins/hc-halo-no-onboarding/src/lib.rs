mod logic;

use std::cell::RefCell;
use std::collections::BTreeSet;

use logic::{
   Joined,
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
   host::{
      current_user,
      now,
   },
   json::{
      Kind,
      Value,
   },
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
use sunbird_sdk::Event;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "randomAnswers",
      title = "Pick random answers",
      description = "Answer every question with a random choice, like a person clicking. Off: answer only the required questions, with their last choice",
      default = true
   )]
   random:  bool,
   #[setting(
      key = "answerOnJoin",
      title = "Answer when you join",
      description = "Answer a server's onboarding questions as soon as you join it",
      default = true
   )]
   on_join: bool,
   #[setting(
      key = "label",
      title = "Row label",
      description = "The row on a server's right-click menu",
      default = "Skip Onboarding"
   )]
   label:   String,
   #[setting(key = "toastDone", title = "Say when done", description = "Show a short note once the questions are answered", default = true)]
   done:    bool,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Guild,
   Row,
}

#[derive(Default)]
struct State {
   hook:     Option<Subscription>,
   row:      Option<Action>,
   /// Servers answered from a join this run, so a second GUILD_CREATE for one (Discord resends
   /// them after an outage) doesn't answer again.
   answered: BTreeSet<u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn log(text: &str) {
   write(Level::Warn, &format!("no-onboarding: {text}"));
}

fn id(json: &Value, key: &str) -> Option<u64> {
   let value = json.get(key)?;
   value.unsigned().or_else(|| value.text()?.parse().ok())
}

fn items(json: &Value, key: &str) -> Vec<Value> {
   json.get(key).filter(|list| list.kind() == Kind::Array).map(|list| list.items()).unwrap_or_default()
}

fn place_row(options: &Options) {
   let row = MenuAction {
      row:         Choice { label: options.label.clone(), icon: None, danger: false },
      priority:    0,
      conditional: false,
      children:    Vec::new(),
   };
   let placed = match add_menu_action(Hook::Row.into(), MenuTarget::Guild, &row) {
      Ok(placed) => Some(placed),
      Err(err) => {
         toast(&format!("No Onboarding: no server menu row here ({})", err.name()));
         None
      },
   };
   STATE.with_borrow_mut(|state| state.row = placed);
}

/// What a GUILD_CREATE says about the signed-in user's membership.
fn joined(json: &Value) -> Joined {
   let me = current_user();
   let mine = items(json, "members").into_iter().find(|member| {
      member.get("user").and_then(|user| id(&user, "id")).is_some_and(|user| Some(user) == me)
   });
   let at = json
      .get("joined_at")
      .or_else(|| mine.as_ref().and_then(|member| member.get("joined_at")))
      .and_then(|text| text.text())
      .and_then(|text| logic::parse_time(&text));
   Joined {
      at,
      flags: mine.as_ref().and_then(|member| member.get("flags")).and_then(|flags| flags.unsigned()),
      lurker: json.get("lurker").and_then(|lurker| lurker.boolean()).unwrap_or(false),
   }
}

/// Answers `guild`'s onboarding questions. `Ok(false)` when it has none.
async fn answer(guild: u64, random: bool) -> Result<bool, String> {
   let response = get(format!("/guilds/{guild}/onboarding")).await.map_err(|err| err.name().to_owned())?;
   if response.status != 200 {
      return Err(logic::refusal(response.status));
   }
   let json = Value::parse(&response.body).ok_or("Discord's answer was not readable")?;
   let prompts: Vec<Prompt> = items(&json, "prompts")
      .iter()
      .filter_map(|prompt| {
         Some(Prompt {
            id:       id(prompt, "id")?,
            required: prompt.get("required").and_then(|required| required.boolean()).unwrap_or(false),
            options:  items(prompt, "options").iter().filter_map(|option| id(option, "id")).collect(),
         })
      })
      .collect();
   if prompts.iter().all(|prompt| prompt.options.is_empty()) {
      return Ok(false);
   }
   let at = now();
   let chosen = logic::choose(&prompts, random, at);
   let body = logic::body(&prompts, &chosen, at);
   let path = format!("/guilds/{guild}/onboarding-responses");
   // POST makes the first answers; a member who already answered once needs PUT.
   let mut status = 0;
   for method in [WriteMethod::Post, WriteMethod::Put] {
      let request = Write { method, path: path.clone(), body: Some(body.clone()) };
      status = send(request).await.map_err(|err| err.name().to_owned())?.status;
      if (200..300).contains(&status) || !(400..500).contains(&status) || status == 429 {
         break;
      }
   }
   if (200..300).contains(&status) { Ok(true) } else { Err(logic::refusal(status)) }
}

async fn run(guild: u64, from_menu: bool) {
   let options = Options::load();
   match answer(guild, options.random).await {
      Ok(true) => {
         if options.done {
            toast("Onboarding answered.");
         }
      },
      Ok(false) => {
         if from_menu {
            toast("This server has no onboarding questions.");
         }
      },
      Err(why) => {
         if from_menu {
            toast(&format!("No Onboarding: {why}"));
         } else {
            log(&format!("couldn't answer a server's onboarding: {why}"));
         }
      },
   }
}

struct NoOnboarding;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, discord_read, discord_write],
   description: "Answers a server's onboarding questions for you, when you join or from the server's menu",
   version: "0.1.0",
   author: "Halo",
   enabled: false,
   warning: "Sends onboarding answers to a server, which can give you its roles and channels",
   tags: Hook,
)]
impl Plugin for NoOnboarding {
   async fn init() -> Result<(), String> {
      let all = Filter { channel: None, guild: None, author: None };
      let hook = subscribe(Hook::Guild.into(), Event::GuildCreate.name(), all).map_err(|err| err.name().to_owned())?;
      STATE.with_borrow_mut(|state| state.hook = Some(hook));
      place_row(&Options::load());
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if key == OptionsKey::Label {
         STATE.with_borrow_mut(|state| state.row = None);
         place_row(&settings);
      }
   }

   async fn gateway_event(_tag: Hook, payload: &Payload) {
      if !Options::load().on_join {
         return;
      }
      let json = payload.json();
      let Some(guild) = payload.guild().or_else(|| id(&json, "id")) else {
         return;
      };
      if !logic::fresh_join(&joined(&json), now()) || !STATE.with_borrow_mut(|state| state.answered.insert(guild)) {
         return;
      }
      run(guild, false).await;
   }

   fn menu_action_visible(_tag: Hook, target: MenuTarget, _id: u64) -> bool {
      target == MenuTarget::Guild
   }

   fn menu_children(_tag: Hook, _target: MenuTarget, _id: u64) -> Vec<Choice> {
      Vec::new()
   }

   async fn menu_action(_tag: Hook, _child: Option<u32>, target: MenuTarget, guild: u64) {
      if target == MenuTarget::Guild {
         run(guild, true).await;
      }
   }
}
