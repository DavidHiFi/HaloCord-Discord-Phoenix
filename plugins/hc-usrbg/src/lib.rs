//! USRBG: draws the banners people set up at USRBG on their profiles, on this screen only.
//!
//! The list of who has one comes from usrbg.is-hardly.online. Each profile Discord loads gets the
//! banner's link as its banner hash, which Sunbird's Desktop build draws from that link.

mod logic;

use std::cell::RefCell;

use sunbird::plugin::{
    discord::{Interceptor, Method, Request, Response, Route},
    discord_write::intercept_responses,
    entities::Body,
    host::now,
    http::{self, fetch},
    json::Value,
    log::{Level, write},
};
use sunbird_sdk::custom_picture;

#[derive(sunbird_sdk::Settings)]
struct Options {
    #[setting(
        key = "nitroFirst",
        title = "Keep Nitro banners",
        description = "People with a Discord banner of their own keep it. Off shows the USRBG one instead",
        default = true
    )]
    nitro_first: bool,
    #[setting(
        key = "refreshHours",
        title = "Refresh the list every (hours)",
        description = "How often to fetch the list of USRBG banners again. 0 fetches it once per start",
        default = 6.0
    )]
    refresh_hours: f64,
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
    Profile,
}

/// The USRBG list: where banners live and who has one.
struct List {
    endpoint: String,
    bucket: String,
    prefix: String,
    users: Value,
}

#[derive(Default)]
struct State {
    hook: Option<Interceptor>,
    list: Option<List>,
    fetched: Option<u64>,
    loading: bool,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn text_of(json: &Value, key: &str) -> Option<String> {
    json.get(key)?.text()
}

async fn load() {
    let hours = Options::load().refresh_hours;
    let due = STATE.with_borrow_mut(|state| {
        let due = !state.loading && logic::stale(state.fetched, now(), hours);
        if due {
            state.loading = true;
        }
        due
    });
    if !due {
        return;
    }
    let request = http::Request {
        method: http::Method::Get,
        url: logic::LIST_URL.to_owned(),
        headers: vec![("accept".to_owned(), "application/json".to_owned())],
        body: None,
    };
    let list = match fetch(request).await {
        Ok(response) if response.status == 200 => String::from_utf8(response.body)
            .ok()
            .and_then(|text| Value::parse(&text))
            .and_then(|json| {
                Some(List {
                    endpoint: text_of(&json, "endpoint")?,
                    bucket: text_of(&json, "bucket")?,
                    prefix: text_of(&json, "prefix").unwrap_or_default(),
                    users: json.get("users")?,
                })
            }),
        Ok(response) => {
            write(
                Level::Warn,
                &format!("the USRBG list answered {}", response.status),
            );
            None
        }
        Err(err) => {
            write(
                Level::Warn,
                &format!("could not fetch the USRBG list: {err:?}"),
            );
            None
        }
    };
    STATE.with_borrow_mut(|state| {
        state.loading = false;
        // A failed fetch tries again on a later profile rather than at once.
        state.fetched = Some(now());
        if list.is_some() {
            state.list = list;
        }
    });
}

/// The banner link for `user`, if USRBG has one.
fn banner_of(user: u64) -> Option<String> {
    STATE.with_borrow(|state| {
        let list = state.list.as_ref()?;
        let etag = list.users.get(&user.to_string())?.text()?;
        Some(logic::banner_url(
            &list.endpoint,
            &list.bucket,
            &list.prefix,
            user,
            &etag,
        ))
    })
}

fn banner_hash(json: &Value, key: &str) -> Option<String> {
    json.get(key)?.get("banner")?.text()
}

struct Usrbg;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   tags: Hook,
   grants: [discord_write, http],
   enabled: false,
   warning: "Downloads the list of USRBG banners from usrbg.is-hardly.online and loads each banner \
             you see from there",
   description: "Shows the free profile banners people set up with USRBG, only on your screen",
   version: "0.1.0",
   author: "HaloCord (from Vencord's USRBG by AutumnVN, katlyn, pylix and TheKodeToad)",
)]
impl Plugin for Usrbg {
    async fn init() -> Result<(), String> {
        let hook = intercept_responses(
            Hook::Profile.into(),
            &Route {
                method: Some(Method::Get),
                endpoint: sunbird_sdk::Api::Profile.into(),
            },
        );
        STATE.with_borrow_mut(|state| state.hook = Some(hook));
        load().await;
        Ok(())
    }

    async fn setting_changed(_key: OptionsKey, _settings: Options) {}

    async fn discord_rewrite_response(
        _tag: Hook,
        request: Request,
        status: u16,
        body: &Body,
    ) -> Option<Response> {
        if !(200..300).contains(&status) {
            return None;
        }
        load().await;
        let json = Value::parse(&body.text()?)?;
        let user = request
            .user
            .or_else(|| json.get("user")?.get("id")?.unsigned())?;
        let link = banner_of(user)?;
        let own = [
            banner_hash(&json, "user"),
            banner_hash(&json, "user_profile"),
        ];
        if !logic::replaces(
            Options::load().nitro_first,
            &[own[0].as_deref(), own[1].as_deref()],
        ) {
            return None;
        }
        let hash = format!("\"{}\"", custom_picture(&link)?);
        let mut changed = false;
        for key in ["user", "user_profile"] {
            if let Some(part) = json.get(key) {
                changed |= part.set("banner", &hash);
            }
        }
        changed.then(|| Response {
            status,
            body: json.to_text(),
        })
    }
}
