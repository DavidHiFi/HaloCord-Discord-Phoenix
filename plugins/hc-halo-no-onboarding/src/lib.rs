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
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Guild,
}

#[derive(Default)]
struct State {
   hook:     Option<Subscription>,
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

/// Answers `guild`'s onboarding questions, if it has any.
async fn answer(guild: u64, random: bool) -> Result<(), String> {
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
      return Ok(());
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
   if (200..300).contains(&status) { Ok(()) } else { Err(logic::refusal(status)) }
}

async fn run(guild: u64) {
   if let Err(why) = answer(guild, Options::load().random).await {
      log(&format!("couldn't answer a server's onboarding: {why}"));
   }
}

struct NoOnboarding;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, discord_read, discord_write],
   description: "Bypasses Discord's onboarding process for quicker server entry",
   version: "0.1.1",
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
      Ok(())
   }

   async fn gateway_event(_tag: Hook, payload: &Payload) {
      let json = payload.json();
      let Some(guild) = payload.guild().or_else(|| id(&json, "id")) else {
         return;
      };
      if !logic::fresh_join(&joined(&json), now()) || !STATE.with_borrow_mut(|state| state.answered.insert(guild)) {
         return;
      }
      run(guild).await;
   }
}
