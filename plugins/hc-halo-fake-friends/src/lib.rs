mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::discord_write_handler::RequestVerdict;
use logic::{
   FRIEND,
   Guard,
   INCOMING,
   MOST,
   Verb,
};
use sunbird::plugin::{
   commands::{
      Branch,
      Command,
      CommandOption,
      CommandShape,
      Invocation,
      OptionKind,
      OptionValue,
      Outcome,
      Subcommand,
      declare_command,
   },
   discord::{
      Endpoint,
      Interceptor,
      Method,
      Pattern,
      Request,
      Response,
      Route,
      get,
   },
   discord_write::{
      intercept_requests,
      intercept_responses,
   },
   entities::Body,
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
   rewrite::enqueue,
   storage,
   types::Place,
   ui::{
      Action,
      Choice,
      MenuAction,
      MenuTarget,
      add_menu_action,
      toast,
   },
};
use sunbird_sdk::{
   Api,
   Event,
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "toastAccepted",
      title = "Say when you accept one",
      description = "Show a short note when you accept a fake friend request",
      default = true
   )]
   accepted: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
   Command,
   Ready,
   Real,
   Requests,
   List,
   MenuFriend,
   MenuRequest,
   MenuCancel,
   MenuRemove,
}

/// The original's rows on a person's menu: add as a friend or request, or take the fake away.
const MENU_ROWS: [(Hook, &str, bool); 4] = [
   (Hook::MenuFriend, "Fake Friend", false),
   (Hook::MenuRequest, "Fake Friend Request", false),
   (Hook::MenuCancel, "Cancel fake request", true),
   (Hook::MenuRemove, "Remove from fake friends", true),
];

const STORE_KEY: &str = "fakes";

/// One fake: the person, whether they show as a friend or a request, since when, and the user
/// object Discord gave for them.
#[derive(Clone)]
struct Fake {
   id:    u64,
   kind:  u8,
   since: u64,
   user:  String,
}

impl Fake {
   fn json(&self) -> String {
      logic::relationship(self.id, self.kind, self.since, &self.user)
   }

   fn name(&self) -> String {
      let user = Value::parse(&self.user);
      let field = |key: &str| user.as_ref()?.get(key)?.text().filter(|text| !text.is_empty());
      field("global_name").or_else(|| field("username")).unwrap_or_else(|| self.id.to_string())
   }
}

#[derive(Default)]
struct State {
   fakes:    Vec<Fake>,
   command:  Option<Command>,
   gateway:  Vec<Subscription>,
   requests: Vec<Interceptor>,
   rows:     Vec<Action>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn log(text: &str) {
   write(Level::Warn, &format!("fake-friends: {text}"));
}

fn id(json: &Value, key: &str) -> Option<u64> {
   let value = json.get(key)?;
   value.unsigned().or_else(|| value.text()?.parse().ok())
}

fn kind_of(id: u64) -> Option<u8> {
   STATE.with_borrow(|state| state.fakes.iter().find(|fake| fake.id == id).map(|fake| fake.kind))
}

fn load() {
   let Some(text) = storage::get(STORE_KEY) else {
      return;
   };
   let Some(list) = Value::parse(&text).filter(|list| list.kind() == Kind::Array) else {
      log("the saved fakes weren't readable; starting empty");
      return;
   };
   let fakes = list
      .items()
      .iter()
      .filter_map(|item| {
         let kind = u8::try_from(item.get("type")?.unsigned()?).ok().filter(|kind| [FRIEND, INCOMING].contains(kind))?;
         Some(Fake {
            id: id(item, "id")?,
            kind,
            since: item.get("since").and_then(|since| since.unsigned()).unwrap_or(0),
            user: item.get("user").filter(|user| user.kind() == Kind::Object)?.to_text(),
         })
      })
      .take(MOST)
      .collect();
   STATE.with_borrow_mut(|state| state.fakes = fakes);
}

fn save() {
   let text = STATE.with_borrow(|state| {
      let all: Vec<String> = state
         .fakes
         .iter()
         .map(|fake| {
            format!("{{\"id\":\"{}\",\"type\":{},\"since\":{},\"user\":{}}}", fake.id, fake.kind, fake.since, fake.user)
         })
         .collect();
      format!("[{}]", all.join(","))
   });
   if let Err(err) = storage::set(STORE_KEY, &text) {
      log(&format!("couldn't save the fakes: {err:?}"));
   }
}

/// Shows `fake` in Discord's friends list, on this computer only.
fn show(fake: &Fake) -> bool {
   match enqueue(Event::RelationshipAdd.name(), &fake.json()) {
      Ok(()) => true,
      Err(err) => {
         log(&format!("HaloCord refused a fake: {}", err.name()));
         false
      },
   }
}

/// Takes `fake` out of Discord's friends list.
fn hide(fake: &Fake) {
   if let Err(err) = enqueue(Event::RelationshipRemove.name(), &logic::removal(fake.id, fake.kind)) {
      log(&format!("couldn't take a fake away: {}", err.name()));
   }
}

fn show_all() {
   let fakes = STATE.with_borrow(|state| state.fakes.clone());
   for fake in &fakes {
      show(fake);
   }
}

/// Forgets fake `id` and, when `hide_it`, takes it off the screen. False when there was none.
fn forget(id: u64, hide_it: bool) -> bool {
   let Some(fake) = STATE.with_borrow_mut(|state| {
      let at = state.fakes.iter().position(|fake| fake.id == id)?;
      Some(state.fakes.remove(at))
   }) else {
      return false;
   };
   save();
   if hide_it {
      hide(&fake);
   }
   true
}

/// The user object Discord gives for `id`, cut to what a relationship carries, or why not.
async fn describe_user(id: u64) -> Result<String, String> {
   let response = match get(format!("/users/{id}")).await {
      Ok(response) => response,
      Err(err) => {
         log(&format!("couldn't describe the person: {}", err.name()));
         return Ok(logic::unknown_user(id));
      },
   };
   if response.status != 200 {
      return Ok(logic::unknown_user(id));
   }
   let Some(user) = Value::parse(&response.body).filter(|user| user.get("id").is_some()) else {
      return Ok(logic::unknown_user(id));
   };
   if user.get("bot").and_then(|bot| bot.boolean()).unwrap_or(false) {
      return Err("bots can't be friends".to_owned());
   }
   let wanted = ["id", "username", "global_name", "discriminator", "avatar", "public_flags", "avatar_decoration_data", "clan", "primary_guild"];
   let parts: Vec<String> = wanted
      .iter()
      .filter_map(|key| user.get(key).map(|value| format!("{}:{}", logic::quoted(key), value.to_text())))
      .collect();
   Ok(format!("{{{}}}", parts.join(",")))
}

/// Whether the signed-in account really has a friend, request or block with `id`.
async fn real_relationship(id: u64) -> bool {
   let Ok(response) = get("/users/@me/relationships".to_owned()).await else {
      return false;
   };
   Value::parse(&response.body)
      .map(|list| list.items())
      .unwrap_or_default()
      .iter()
      .any(|entry| self::id(entry, "id") == Some(id))
}

fn user_argument(invocation: &Invocation) -> Option<u64> {
   invocation.arguments.iter().find_map(|argument| match argument.value {
      OptionValue::User(id) | OptionValue::Mentionable(id) => Some(id),
      _ => None,
   })
}

async fn add(invocation: &Invocation) -> Result<String, String> {
   let who = user_argument(invocation).ok_or("pick someone")?;
   let request = invocation
      .arguments
      .iter()
      .any(|argument| argument.name == "request" && matches!(argument.value, OptionValue::Boolean(true)));
   add_user(who, request).await
}

fn place_rows() -> Vec<Action> {
   MENU_ROWS
      .iter()
      .filter_map(|(tag, label, danger)| {
         let row = MenuAction {
            row:         Choice { label: (*label).to_owned(), icon: None, danger: *danger },
            priority:    0,
            conditional: true,
            children:    Vec::new(),
         };
         add_menu_action((*tag).into(), MenuTarget::User, &row)
            .inspect_err(|err| write(Level::Info, &format!("hc-halo-fake-friends: no {label} row: {}", err.name())))
            .ok()
      })
      .collect()
}

async fn add_user(who: u64, request: bool) -> Result<String, String> {
   if Some(who) == current_user() {
      return Err("you can't be your own friend".to_owned());
   }
   if kind_of(who).is_some() {
      return Err("they are already a fake friend or request; remove them first".to_owned());
   }
   if STATE.with_borrow(|state| state.fakes.len()) >= MOST {
      return Err(format!("you have {MOST} fakes; remove some first"));
   }
   if real_relationship(who).await {
      return Err("you already have a real friendship, request or block with them".to_owned());
   }
   let user = describe_user(who).await?;
   let fake = Fake { id: who, kind: if request { INCOMING } else { FRIEND }, since: now(), user };
   // Again after the waits: another command may have added one meanwhile.
   if kind_of(who).is_some() || STATE.with_borrow(|state| state.fakes.len()) >= MOST {
      return Err("the list changed meanwhile; try again".to_owned());
   }
   if !show(&fake) {
      return Err("HaloCord refused to show it".to_owned());
   }
   let name = fake.name();
   STATE.with_borrow_mut(|state| state.fakes.push(fake));
   save();
   Ok(if request {
      format!("{name} now shows a friend request on your screen only.")
   } else {
      format!("{name} now shows as your friend on your screen only.")
   })
}

async fn command(invocation: &Invocation) -> String {
   match invocation.path.last().map(String::as_str).unwrap_or_default() {
      "add" => add(invocation).await.unwrap_or_else(|why| format!("No fake added: {why}")),
      "remove" => match user_argument(invocation) {
         Some(who) if forget(who, true) => "Removed the fake.".to_owned(),
         Some(_) => "They aren't a fake friend or request.".to_owned(),
         None => "Pick someone.".to_owned(),
      },
      "list" => {
         let names: Vec<String> =
            STATE.with_borrow(|state| state.fakes.iter().map(|fake| logic::describe(&fake.name(), fake.kind)).collect());
         if names.is_empty() { "You have no fake friends or requests.".to_owned() } else { names.join("\n") }
      },
      "clear" => {
         let ids: Vec<u64> = STATE.with_borrow(|state| state.fakes.iter().map(|fake| fake.id).collect());
         for id in &ids {
            forget(*id, true);
         }
         format!("Removed {} fake{}.", ids.len(), if ids.len() == 1 { "" } else { "s" })
      },
      _ => String::new(),
   }
}

fn declare() -> Result<Command, String> {
   let person = |description: &str| CommandOption {
      name: "user".to_owned(),
      description: description.to_owned(),
      kind: OptionKind::User,
      required: true,
      ..Default::default()
   };
   let request = CommandOption {
      name: "request".to_owned(),
      description: "Show it as a friend request from them instead of a friend".to_owned(),
      kind: OptionKind::Boolean,
      required: false,
      ..Default::default()
   };
   let branch = |name: &str, description: &str, options: Vec<CommandOption>| {
      Branch::Subcommand(Subcommand { name: name.to_owned(), description: description.to_owned(), options })
   };
   let shape = CommandShape::Subcommands(vec![
      branch("add", "Show someone as your friend, on your screen only", vec![person("Who to show"), request]),
      branch("remove", "Take a fake friend or request away", vec![person("Who to take away")]),
      branch("list", "List your fake friends and requests", vec![]),
      branch("clear", "Take every fake friend and request away", vec![]),
   ]);
   declare_command(Hook::Command.into(), "fakefriend", "Fake friends and friend requests only you can see", None, &shape)
      .map_err(|err| format!("/fakefriend: {err:?}"))
}

fn hooks() -> Result<(Vec<Subscription>, Vec<Interceptor>), String> {
   let all = || Filter { channel: None, guild: None, author: None };
   let mut gateway = Vec::new();
   for (hook, event) in [
      (Hook::Ready, Event::Ready.name()),
      (Hook::Real, Event::RelationshipAdd.name()),
      (Hook::Real, Event::RelationshipUpdate.name()),
   ] {
      gateway.push(subscribe(hook.into(), event, all()).map_err(|err| err.name().to_owned())?);
   }
   let requests = vec![
      // The list itself and every request about one person (accept, remove, nickname, block).
      intercept_requests(Hook::Requests.into(), &Route {
         method:   None,
         endpoint: Endpoint::Path(Pattern { prefix: "/users/@me/relationships".to_owned(), suffix: None }),
      }),
      intercept_responses(Hook::List.into(), &Route { method: Some(Method::Get), endpoint: Api::Relationships.into() }),
   ];
   Ok((gateway, requests))
}

fn verb(method: Method) -> Verb {
   match method {
      Method::Get => Verb::Get,
      Method::Post => Verb::Post,
      Method::Put => Verb::Put,
      Method::Patch => Verb::Patch,
      Method::Delete => Verb::Delete,
   }
}

/// What a request about a fake gets: nothing about a fake ever reaches Discord.
fn screen(request: &Request, body: &Body) -> RequestVerdict {
   let verb = verb(request.method);
   if verb == Verb::Get {
      return RequestVerdict::Keep;
   }
   let Some(who) = logic::target(&request.path) else {
      // A request about several people at once: drop it when its body names a fake.
      let text = body.text().unwrap_or_default();
      let names_fake = STATE.with_borrow(|state| state.fakes.iter().any(|fake| logic::names(&text, fake.id)));
      return if names_fake { RequestVerdict::Drop } else { RequestVerdict::Keep };
   };
   match logic::guard(verb, kind_of(who)) {
      Guard::Keep => RequestVerdict::Keep,
      Guard::Drop => RequestVerdict::Drop,
      // A PUT naming another type (a block) takes the fake away instead.
      Guard::Accept if body.json().and_then(|json| json.get("type")?.unsigned()).is_some_and(|kind| kind != u64::from(FRIEND)) => {
         forget(who, true);
         RequestVerdict::Drop
      },
      Guard::Accept => {
         let fake = STATE.with_borrow_mut(|state| {
            let fake = state.fakes.iter_mut().find(|fake| fake.id == who)?;
            fake.kind = FRIEND;
            fake.since = now();
            Some(fake.clone())
         });
         if let Some(fake) = fake {
            save();
            show(&fake);
            if Options::load().accepted {
               toast(&format!("{} is now a fake friend, on your screen only", fake.name()));
            }
         }
         RequestVerdict::Drop
      },
      Guard::Remove => {
         forget(who, true);
         RequestVerdict::Drop
      },
   }
}

/// Discord's relationship list with the fakes added, so a refresh keeps them.
fn splice(status: u16, body: &Body) -> Option<Response> {
   if status != 200 {
      return None;
   }
   let fakes: Vec<(u64, String)> = STATE.with_borrow(|state| state.fakes.iter().map(|fake| (fake.id, fake.json())).collect());
   if fakes.is_empty() {
      return None;
   }
   let list = body.json().filter(|list| list.kind() == Kind::Array)?;
   let real: Vec<(u64, String)> = list.items().iter().filter_map(|entry| Some((id(entry, "id")?, entry.to_text()))).collect();
   Some(Response { status, body: logic::merge(&real, &fakes) })
}

struct FakeFriends;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   tags: Hook,
   grants: [gateway, rewrite, discord_read, discord_write],
   enabled: false,
   description: "/fakefriend shows people as your friends or friend requests on your screen only. Nothing is ever sent",
   version: "0.2.1",
   author: "Halo",
)]
impl Plugin for FakeFriends {
   async fn init() -> Result<(), String> {
      load();
      let command = declare()?;
      let (gateway, requests) = hooks()?;
      let rows = place_rows();
      STATE.with_borrow_mut(|state| {
         state.rows = rows;
         state.command = Some(command);
         state.gateway = gateway;
         state.requests = requests;
      });
      // Turned on after Discord started: READY has passed, so show them now.
      if current_user().is_some() {
         show_all();
      }
      Ok(())
   }

   fn menu_action_visible(tag: Hook, _target: MenuTarget, id: u64) -> bool {
      if Some(id) == current_user() {
         return false;
      }
      match tag {
         Hook::MenuFriend | Hook::MenuRequest => kind_of(id).is_none(),
         Hook::MenuCancel => kind_of(id) == Some(INCOMING),
         Hook::MenuRemove => kind_of(id) == Some(FRIEND),
         _ => false,
      }
   }

   async fn menu_action(tag: Hook, _child: Option<u32>, _target: MenuTarget, id: u64) {
      let note = match tag {
         Hook::MenuFriend | Hook::MenuRequest => {
            add_user(id, tag == Hook::MenuRequest).await.unwrap_or_else(|why| format!("No fake added: {why}"))
         },
         Hook::MenuCancel | Hook::MenuRemove if forget(id, true) => "Removed the fake.".to_owned(),
         _ => return,
      };
      toast(&note);
   }

   async fn invoked(_tag: Hook, invocation: Invocation, _place: Place) -> Outcome {
      let answer = command(&invocation).await;
      if answer.is_empty() { Outcome::None } else { Outcome::Reply(answer) }
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      let json = payload.json();
      match tag {
         Hook::Ready => {
            // A real friendship, request or block with a fake's person wins over the fake.
            let real: Vec<u64> = json
               .get("relationships")
               .map(|list| list.items())
               .unwrap_or_default()
               .iter()
               .filter_map(|entry| id(entry, "id"))
               .collect();
            for who in real.iter().filter(|who| kind_of(**who).is_some()) {
               forget(*who, false);
            }
            show_all();
         },
         // Payloads Sunbird feeds in never reach plugins, so this is Discord's own: the real one
         // replaces the fake.
         Hook::Real => {
            if let Some(who) = id(&json, "id") {
               forget(who, false);
            }
         },
         _ => {},
      }
   }

   fn discord_request(_tag: Hook, request: Request, body: &Body) -> RequestVerdict {
      screen(&request, body)
   }

   async fn discord_rewrite_response(_tag: Hook, _request: Request, status: u16, body: &Body) -> Option<Response> {
      splice(status, body)
   }
}
