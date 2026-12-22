//! Disguise: shows a person with someone else's name and picture, on this screen only.
//!
//! Copy a look from one person's menu, then put it on another from theirs. Their name changes
//! everywhere Discord draws it, and their picture changes in chat and on their profile. Nothing
//! is sent to Discord, and nobody else sees it.

mod logic;

use std::{cell::RefCell, collections::BTreeMap};

use exports::sunbird::plugin::rewrite_handler;
use logic::{Look, Row};
use sunbird::plugin::{
    discord::{Interceptor, Method, Request, Response, Route},
    discord_write::intercept_responses,
    entities::Body,
    gateway::{Filter, Payload, Subscription, subscribe},
    host::current_user,
    json::{Kind, Value},
    log::{Level, write},
    rewrite::{LocalOverride, intercept, rename_user, set_raw_json},
    storage,
    stores::{Cell, sql},
    ui::{Action, Choice, MenuAction, MenuTarget, add_menu_action, toast},
};
use sunbird_sdk::{Api, Event, custom_picture};

#[derive(sunbird_sdk::Settings)]
struct Options {
    #[setting(
        key = "names",
        title = "Change names",
        description = "Show disguised people with the copied name",
        default = true
    )]
    names: bool,
    #[setting(
        key = "pictures",
        title = "Change pictures",
        description = "Show disguised people with the copied picture in chat and on their profile",
        default = true
    )]
    pictures: bool,
    #[setting(
        key = "clearAll",
        title = "Remove every disguise",
        description = "Type yes here to show everyone as they really are again",
        default = ""
    )]
    clear: String,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
    Ready,
    MessageCreate,
    MessageUpdate,
    Messages,
    Profile,
    Row,
}

const PICKED: &str = "picked";
const WORN: &str = "disguises";

/// A user object from the cache, keyed by the id padded to 20 digits.
const USER: &str = "SELECT CAST(v AS TEXT) FROM users WHERE k = printf('%020d', ?1)";

#[derive(Default)]
struct State {
    picked: Option<Look>,
    worn: BTreeMap<u64, Look>,
    names: BTreeMap<u64, LocalOverride>,
    hooks: Vec<Subscription>,
    watchers: Vec<Interceptor>,
    row: Option<Action>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn text_of(json: &Value, key: &str) -> Option<String> {
    json.get(key)?.text()
}

fn look_from(json: &Value) -> Option<Look> {
    let id = json.get("id")?;
    Some(Look {
        id: id
            .text()
            .and_then(|text| text.parse().ok())
            .or_else(|| id.unsigned())?,
        username: text_of(json, "username")?,
        global_name: text_of(json, "global_name"),
        avatar: text_of(json, "avatar"),
    })
}

fn load_saved() -> (Option<Look>, BTreeMap<u64, Look>) {
    let picked = storage::get(PICKED).and_then(|text| look_from(&Value::parse(&text)?));
    let worn = storage::get(WORN)
        .and_then(|text| Value::parse(&text))
        .map(|json| {
            json.entries()
                .into_iter()
                .filter_map(|(id, look)| Some((id.parse().ok()?, look_from(&look)?)))
                .collect()
        })
        .unwrap_or_default();
    (picked, worn)
}

fn save(key: &str, json: Option<String>) {
    let result = match json {
        Some(json) => storage::set(key, &json),
        None => {
            storage::delete(key);
            Ok(())
        }
    };
    if let Err(err) = result {
        write(
            Level::Warn,
            &format!("could not save {key}: {}", err.name()),
        );
    }
}

fn save_worn(worn: &BTreeMap<u64, Look>) {
    save(WORN, (!worn.is_empty()).then(|| logic::encode(worn)));
}

async fn cached_user(id: u64) -> Option<Look> {
    let rows = sql(USER.to_owned(), vec![id.to_string()]).await.ok()?;
    let text = match rows.rows.first()?.first()? {
        Cell::Text(text) => text.clone(),
        Cell::Blob(bytes) => String::from_utf8(bytes.clone()).ok()?,
        _ => return None,
    };
    look_from(&Value::parse(&text)?)
}

/// Shows `user`'s copied name, or their own when `look` is `None`.
async fn rename(user: u64, look: Option<&Look>) {
    STATE.with_borrow_mut(|state| state.names.remove(&user));
    let Some(look) = look.filter(|_| Options::load().names) else {
        return;
    };
    match rename_user(user, None, look.shown_name().to_owned()).await {
        Ok(handle) => STATE.with_borrow_mut(|state| {
            state.names.insert(user, handle);
        }),
        Err(err) => write(Level::Warn, &format!("could not rename {user}: {err}")),
    }
}

async fn rename_all() {
    let worn = STATE.with_borrow(|state| state.worn.clone());
    for (user, look) in &worn {
        rename(*user, Some(look)).await;
    }
}

/// Puts the copied look on a user object: name and picture.
fn dress(user: &Value, look: &Look, names: bool, pictures: bool) -> bool {
    let mut changed = false;
    if names {
        changed |= user.set("username", &logic::quoted(&look.username));
        let global = look
            .global_name
            .as_deref()
            .map_or_else(|| "null".to_owned(), logic::quoted);
        changed |= user.set("global_name", &global);
    }
    if pictures && let Some(hash) = custom_picture(&look.avatar_url()) {
        changed |= user.set("avatar", &logic::quoted(&hash));
    }
    changed
}

fn worn_by(user: u64) -> Option<Look> {
    STATE.with_borrow(|state| state.worn.get(&user).cloned())
}

/// Dresses a message's author, and drops their server picture so the copied one shows.
fn dress_message(message: &Value, options: &Options) -> bool {
    let Some(author) = message.get("author") else {
        return false;
    };
    let Some(look) = author
        .get("id")
        .and_then(|id| id.text()?.parse().ok())
        .and_then(worn_by)
    else {
        return false;
    };
    let mut changed = dress(&author, &look, options.names, options.pictures);
    if options.pictures
        && let Some(member) = message.get("member")
    {
        changed |= member.set("avatar", "null");
    }
    changed
}

fn place_row() {
    STATE.with_borrow_mut(|state| state.row = None);
    let row = MenuAction {
        row: Choice {
            label: "Disguise".to_owned(),
            icon: None,
            danger: false,
        },
        priority: 0,
        conditional: true,
        children: Vec::new(),
    };
    match add_menu_action(Hook::Row.into(), MenuTarget::User, &row) {
        Ok(action) => STATE.with_borrow_mut(|state| state.row = Some(action)),
        Err(err) => write(Level::Warn, &format!("menu row: {}", err.name())),
    }
}

fn rows_for(person: u64) -> Vec<Row> {
    STATE.with_borrow(|state| {
        logic::rows(
            person,
            state.picked.as_ref(),
            state.worn.contains_key(&person),
        )
    })
}

async fn clear_all() {
    let worn = STATE.with_borrow_mut(|state| {
        state.names.clear();
        std::mem::take(&mut state.worn)
    });
    save_worn(&BTreeMap::new());
    toast(&format!(
        "Disguise: removed {} disguises. Pictures change back as Discord reloads them",
        worn.len()
    ));
}

struct Disguise;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   tags: Hook,
   grants: [gateway, rewrite, discord_write],
   enabled: false,
   description: "Shows a person with someone else's name and picture, only on your screen",
   version: "0.1.0",
   author: "HaloCord (from TestCord's Disguise)",
)]
impl Plugin for Disguise {
    async fn init() -> Result<(), String> {
        let all = || Filter {
            channel: None,
            guild: None,
            author: None,
        };
        let hooks = vec![
            subscribe(Hook::Ready.into(), Event::Ready.name(), all())
                .map_err(|err| err.name().to_owned())?,
            intercept(
                Hook::MessageCreate.into(),
                Event::MessageCreate.name(),
                all(),
            )?,
            intercept(
                Hook::MessageUpdate.into(),
                Event::MessageUpdate.name(),
                all(),
            )?,
        ];
        let route = |endpoint: Api| Route {
            method: Some(Method::Get),
            endpoint: endpoint.into(),
        };
        let watchers = vec![
            intercept_responses(Hook::Messages.into(), &route(Api::Messages)),
            intercept_responses(Hook::Profile.into(), &route(Api::Profile)),
        ];
        let (picked, worn) = load_saved();
        STATE.with_borrow_mut(|state| {
            state.hooks = hooks;
            state.watchers = watchers;
            state.picked = picked;
            state.worn = worn;
        });
        place_row();
        rename_all().await;
        Ok(())
    }

    async fn setting_changed(key: OptionsKey, settings: Options) {
        match key {
            OptionsKey::Names => {
                STATE.with_borrow_mut(|state| state.names.clear());
                if settings.names {
                    rename_all().await;
                }
            }
            OptionsKey::Clear if settings.clear.trim().eq_ignore_ascii_case("yes") => {
                clear_all().await
            }
            _ => {}
        }
    }

    async fn gateway_event(tag: Hook, _payload: &Payload) {
        if tag == Hook::Ready {
            rename_all().await;
        }
    }

    fn rewrite(tag: Hook, payload: &Payload) -> rewrite_handler::Verdict {
        if matches!(tag, Hook::MessageCreate | Hook::MessageUpdate) {
            let json = payload.json();
            if dress_message(&json, &Options::load())
                && let Err(err) = set_raw_json(payload, &json.to_text())
            {
                write(Level::Warn, &format!("dressing a message: {}", err.name()));
            }
        }
        rewrite_handler::Verdict::Keep
    }

    async fn discord_rewrite_response(
        tag: Hook,
        request: Request,
        status: u16,
        body: &Body,
    ) -> Option<Response> {
        if !(200..300).contains(&status) || STATE.with_borrow(|state| state.worn.is_empty()) {
            return None;
        }
        let options = Options::load();
        let json = Value::parse(&body.text()?)?;
        match tag {
            Hook::Messages => {
                if json.kind() != Kind::Array {
                    return None;
                }
                let items = json.items();
                let mut changed = false;
                for item in &items {
                    changed |= dress_message(item, &options);
                }
                let texts: Vec<String> = items.iter().map(Value::to_text).collect();
                changed.then(|| Response {
                    status,
                    body: format!("[{}]", texts.join(",")),
                })
            }
            Hook::Profile => {
                let person = request
                    .user
                    .or_else(|| json.get("user")?.get("id")?.text()?.parse().ok())?;
                let look = worn_by(person)?;
                let mut changed = dress(&json.get("user")?, &look, options.names, options.pictures);
                if options.pictures {
                    for key in ["user_profile", "guild_member_profile"] {
                        if let Some(part) = json.get(key) {
                            changed |= part.set("banner", "null");
                        }
                    }
                    if let Some(member) = json.get("guild_member") {
                        changed |= member.set("avatar", "null");
                    }
                }
                changed.then(|| Response {
                    status,
                    body: json.to_text(),
                })
            }
            _ => None,
        }
    }

    fn menu_action_visible(_tag: Hook, target: MenuTarget, id: u64) -> bool {
        target == MenuTarget::User && current_user() != Some(id) && !rows_for(id).is_empty()
    }

    fn menu_children(_tag: Hook, _target: MenuTarget, id: u64) -> Vec<Choice> {
        rows_for(id)
            .iter()
            .map(|row| Choice {
                label: row.label(),
                icon: None,
                danger: *row == Row::TakeOff,
            })
            .collect()
    }

    async fn menu_action(_tag: Hook, child: Option<u32>, target: MenuTarget, id: u64) {
        if target != MenuTarget::User || current_user() == Some(id) {
            return;
        }
        let rows = rows_for(id);
        let Some(row) = child.and_then(|child| rows.get(child as usize)) else {
            return;
        };
        match row {
            Row::Pick => {
                let Some(look) = cached_user(id).await else {
                    toast(
                        "Disguise: Discord has not loaded this person yet. Open their profile and try again",
                    );
                    return;
                };
                save(PICKED, Some(logic::encode_look(&look)));
                toast(&format!("Disguise: copied {}'s look", look.shown_name()));
                STATE.with_borrow_mut(|state| state.picked = Some(look));
            }
            Row::Wear(_) => {
                let Some(look) = STATE.with_borrow(|state| state.picked.clone()) else {
                    return;
                };
                STATE.with_borrow_mut(|state| {
                    state.worn.insert(id, look.clone());
                    save_worn(&state.worn);
                });
                rename(id, Some(&look)).await;
                toast("Disguise: on. Their picture changes as Discord loads it again");
            }
            Row::TakeOff => {
                STATE.with_borrow_mut(|state| {
                    state.worn.remove(&id);
                    save_worn(&state.worn);
                });
                rename(id, None).await;
            }
        }
    }
}
