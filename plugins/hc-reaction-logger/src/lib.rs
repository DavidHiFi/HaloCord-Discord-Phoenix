mod logic;

use std::cell::RefCell;

use logic::{
   Reaction,
   Recent,
   Rules,
};
use sunbird::plugin::{
   gateway::{
      Filter,
      GatewayError,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      now,
   },
   json::Value,
   ui::{
      notify,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "dms",
      title = "In direct messages",
      description = "Tell me about reactions on my messages in DMs and group DMs",
      default = true
   )]
   dms:         bool,
   #[setting(
      key = "servers",
      title = "In servers",
      description = "Tell me about reactions on my messages in servers",
      default = true
   )]
   servers:     bool,
   #[setting(
      key = "banner",
      title = "Windows banner",
      description = "Show a desktop banner. Off shows a small note inside Discord instead",
      default = true
   )]
   banner:      bool,
   #[setting(
      key = "sticky",
      title = "Keep banners up",
      description = "Leave the banner until it is closed",
      default = false
   )]
   sticky:      bool,
   #[setting(
      key = "ignoreBots",
      title = "Ignore bots",
      description = "Skip reactions added by bots",
      default = true
   )]
   ignore_bots: bool,
   #[setting(
      key = "ignoreSelf",
      title = "Ignore my own reactions",
      description = "Skip reactions you add yourself",
      default = true
   )]
   ignore_self: bool,
   #[setting(
      key = "quietSeconds",
      title = "Quiet time per message (seconds)",
      description = "After a banner, stay quiet about the same message for this long",
      default = 15.0
   )]
   quiet:       f64,
}

thread_local! {
   static HOOK: RefCell<Option<Subscription>> = const { RefCell::new(None) };
   static RECENT: RefCell<Recent> = RefCell::new(Recent::default());
}

fn id(json: &Value, key: &str) -> Option<u64> {
   json.get(key).and_then(|value| value.unsigned())
}

/// The reacting member's shown name, when the event carries one.
fn name(json: &Value) -> Option<String> {
   let member = json.get("member")?;
   let user = member.get("user");
   member
      .get("nick")
      .and_then(|nick| nick.text())
      .or_else(|| user.as_ref()?.get("global_name")?.text())
      .or_else(|| user.as_ref()?.get("username")?.text())
}

struct ReactionLogger;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   description: "Tells you when someone reacts to one of your messages",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for ReactionLogger {
   async fn init() -> Result<(), String> {
      let hook = subscribe(0, "MESSAGE_REACTION_ADD", Filter {
         channel: None,
         guild:   None,
         author:  None,
      })
      .map_err(|err: GatewayError| format!("MESSAGE_REACTION_ADD: {}", err.name()))?;
      HOOK.set(Some(hook));
      Ok(())
   }

   async fn gateway_event(_tag: u32, payload: &Payload) {
      let Some(me) = current_user() else { return };
      let json = payload.json();
      let (Some(user), Some(message)) = (id(&json, "user_id"), id(&json, "message_id")) else {
         return;
      };
      let options = Options::load();
      let bot = json
         .get("member")
         .and_then(|member| member.get("user")?.get("bot")?.boolean())
         .unwrap_or(false);
      let reaction = Reaction {
         me,
         user,
         author: id(&json, "message_author_id"),
         guild: id(&json, "guild_id"),
         message,
         bot,
         at: now(),
      };
      #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
      let rules = Rules {
         in_dms:      options.dms,
         in_servers:  options.servers,
         ignore_bots: options.ignore_bots,
         ignore_self: options.ignore_self,
         quiet:       (options.quiet.clamp(0.0, 86_400.0) * 1000.0) as u64,
      };
      if !RECENT.with_borrow_mut(|recent| recent.admit(&reaction, &rules)) {
         return;
      }
      let emoji = json.get("emoji");
      let emoji = logic::emoji(
         emoji.as_ref().and_then(|emoji| emoji.get("name")?.text()).as_deref(),
         emoji.as_ref().and_then(|emoji| emoji.get("id")?.unsigned()).is_some(),
      );
      let who = name(&json).unwrap_or_else(|| "Someone".to_owned());
      let line = format!("{who} reacted {emoji} to your message");
      if options.banner {
         notify("New reaction", Some(&line), options.sticky);
      } else {
         toast(&line);
      }
   }
}
