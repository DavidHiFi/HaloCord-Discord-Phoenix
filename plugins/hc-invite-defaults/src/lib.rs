mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::discord_write_handler::RequestVerdict;
use logic::{
   Sent,
   Wanted,
};
use sunbird::plugin::{
   discord::{
      Endpoint,
      Interceptor,
      Method,
      Pattern,
      Request,
      Route,
   },
   discord_write::intercept_requests,
   entities::Body,
   json::{
      Kind,
      Value,
   },
};

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum Lasts {
   #[choice(value = "1800", label = "30 minutes")]
   HalfHour,
   #[choice(value = "3600", label = "1 hour")]
   Hour,
   #[choice(value = "21600", label = "6 hours")]
   SixHours,
   #[choice(value = "43200", label = "12 hours")]
   HalfDay,
   #[choice(value = "86400", label = "1 day")]
   Day,
   #[choice(value = "604800", label = "7 days")]
   Week,
   #[choice(value = "0", label = "Never")]
   Forever,
}

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum Uses {
   #[choice(value = "0", label = "No limit")]
   Unlimited,
   #[choice(value = "1", label = "1 use")]
   One,
   #[choice(value = "5", label = "5 uses")]
   Five,
   #[choice(value = "10", label = "10 uses")]
   Ten,
   #[choice(value = "25", label = "25 uses")]
   TwentyFive,
   #[choice(value = "50", label = "50 uses")]
   Fifty,
   #[choice(value = "100", label = "100 uses")]
   Hundred,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "inviteDuration",
      title = "Expire after",
      description = "How long new invite links keep working",
      default = Lasts::Forever
   )]
   lasts:          Lasts,
   #[setting(
      key = "maxUses",
      title = "Most uses",
      description = "How many people can join with one new invite link",
      default = Uses::Unlimited
   )]
   uses:           Uses,
   #[setting(
      key = "temporaryMembership",
      title = "Temporary membership",
      description = "People who join with a new link leave again when they go offline, unless \
                     they get a role",
      default = false
   )]
   temporary:      bool,
   #[setting(
      key = "overridePicks",
      title = "Also replace what I pick",
      description = "Use these settings even when you change them in Discord's invite window",
      default = false
   )]
   override_picks: bool,
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   Create,
}

thread_local! {
   static HOOK: RefCell<Option<Interceptor>> = const { RefCell::new(None) };
}

fn wanted(options: &Options) -> Wanted {
   Wanted {
      age:       logic::number(options.lasts.as_str(), 0),
      uses:      logic::number(options.uses.as_str(), 0),
      temporary: options.temporary,
   }
}

fn sent(json: &Value) -> Sent {
   Sent {
      age:       json.get("max_age").and_then(|value| value.integer()),
      uses:      json.get("max_uses").and_then(|value| value.integer()),
      temporary: json.get("temporary").and_then(|value| value.boolean()),
   }
}

struct InviteDefaults;

#[sunbird_sdk::plugin(
   settings: Options,
   tags: Hook,
   grants: [discord_write],
   enabled: false,
   warning: "Changes how long the invite links you make last and how many people can use them",
   description: "New invite links use the expiry, use limit and membership you pick here",
   version: "0.1.0",
   author: "HaloCord (from Equicord's InviteDefaults by VillainsRule)",
)]
impl Plugin for InviteDefaults {
   async fn init() -> Result<(), String> {
      let route = Route {
         method:   Some(Method::Post),
         endpoint: Endpoint::Path(Pattern {
            prefix: "/channels/".to_owned(),
            suffix: Some("/invites".to_owned()),
         }),
      };
      HOOK.set(Some(intercept_requests(Hook::Create.into(), &route)));
      Ok(())
   }

   fn discord_request(_tag: Hook, _request: Request, body: &Body) -> RequestVerdict {
      let options = Options::load();
      let json = match body.json() {
         Some(json) if json.kind() == Kind::Object => json,
         Some(_) => return RequestVerdict::Keep,
         None if body.text().is_none_or(|text| text.trim().is_empty()) => {
            let Some(json) = Value::parse("{}") else {
               return RequestVerdict::Keep;
            };
            json
         },
         None => return RequestVerdict::Keep,
      };
      let Some(out) = logic::rewrite(sent(&json), wanted(&options), options.override_picks) else {
         return RequestVerdict::Keep;
      };
      let written = json.set("max_age", &out.age.to_string())
         && json.set("max_uses", &out.uses.to_string())
         && json.set("temporary", if out.temporary { "true" } else { "false" });
      if !written {
         return RequestVerdict::Keep;
      }
      RequestVerdict::Replace(json.to_text())
   }
}
