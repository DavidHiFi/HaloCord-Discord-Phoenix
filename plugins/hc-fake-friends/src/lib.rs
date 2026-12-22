//! Fake Friends: lists people as friends or friend requests on this screen only.
//!
//! A row in the menu on a person adds them. Each start, the list is handed to Discord as if the
//! friendships had just arrived, so the friends list and its counts include them. Nothing is sent
//! to Discord, and the people on the list never know.

mod logic;

use std::{cell::RefCell, collections::BTreeMap};

use logic::{Fake, Kind};
use sunbird::plugin::{
    gateway::{Filter, Payload, Subscription, subscribe},
    host::{current_user, now},
    json::Value,
    log::{Level, write},
    rewrite::enqueue,
    storage,
    stores::{Cell, sql},
    ui::{Action, Choice, MenuAction, MenuTarget, add_menu_action, toast},
};
use sunbird_sdk::Event;

#[derive(sunbird_sdk::Settings)]
struct Options {
    #[setting(
        key = "menuRow",
        title = "Menu row",
        description = "Add a Fake Friends row to the menu on a person",
        default = true
    )]
    menu_row: bool,
    #[setting(
        key = "clearAll",
        title = "Remove everyone",
        description = "Type yes here to take everyone off the made-up list",
        default = ""
    )]
    clear: String,
}

const KEY: &str = "fakes";
const READY: u32 = 1;
const ROW: u32 = 2;

/// The user object for `id` from the cache, keyed by the id padded to 20 digits.
const USER: &str = "SELECT CAST(v AS TEXT) FROM users WHERE k = printf('%020d', ?1)";

#[derive(Default)]
struct State {
    list: BTreeMap<u64, Fake>,
    hooks: Vec<Subscription>,
    row: Option<Action>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn load_list() -> BTreeMap<u64, Fake> {
    let Some(json) = storage::get(KEY).and_then(|text| Value::parse(&text)) else {
        return BTreeMap::new();
    };
    json.entries()
        .into_iter()
        .filter_map(|(id, entry)| {
            Some((
                id.parse().ok()?,
                Fake {
                    kind: Kind::from_name(&entry.get("kind")?.text()?)?,
                    user: entry.get("user")?.to_text(),
                },
            ))
        })
        .collect()
}

fn save_list(list: &BTreeMap<u64, Fake>) {
    let result = if list.is_empty() {
        storage::delete(KEY);
        Ok(())
    } else {
        storage::set(KEY, &logic::encode(list))
    };
    if let Err(err) = result {
        write(
            Level::Warn,
            &format!("could not save the list: {}", err.name()),
        );
    }
}

fn since() -> String {
    hcs_logic::local::iso_time(now())
}

/// Hands every made-up friendship to Discord again.
fn replay() {
    let list = STATE.with_borrow(|state| state.list.clone());
    let since = since();
    for (id, fake) in &list {
        if let Err(err) = enqueue(
            Event::RelationshipAdd.name(),
            &logic::relationship(*id, fake, &since),
        ) {
            write(Level::Warn, &format!("could not add {id}: {}", err.name()));
        }
    }
}

async fn user_json(id: u64) -> String {
    let cached = sql(USER.to_owned(), vec![id.to_string()])
        .await
        .ok()
        .and_then(|rows| match rows.rows.first()?.first()? {
            Cell::Text(text) => Some(text.clone()),
            Cell::Blob(bytes) => String::from_utf8(bytes.clone()).ok(),
            _ => None,
        });
    cached
        .filter(|text| Value::parse(text).is_some())
        .unwrap_or_else(|| logic::bare_user(id))
}

fn place_row(on: bool) {
    STATE.with_borrow_mut(|state| state.row = None);
    if !on {
        return;
    }
    let choice = |label: &str| Choice {
        label: label.to_owned(),
        icon: None,
        danger: false,
    };
    let row = MenuAction {
        row: choice("Fake Friends"),
        priority: 0,
        conditional: true,
        children: logic::rows(None).into_iter().map(choice).collect(),
    };
    match add_menu_action(ROW, MenuTarget::User, &row) {
        Ok(action) => STATE.with_borrow_mut(|state| state.row = Some(action)),
        Err(err) => write(Level::Warn, &format!("menu row: {}", err.name())),
    }
}

fn on_list(id: u64) -> Option<Kind> {
    STATE.with_borrow(|state| state.list.get(&id).map(|fake| fake.kind))
}

struct FakeFriends;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, rewrite],
   enabled: false,
   description: "Lists people you pick as friends or friend requests, only on your screen",
   version: "0.1.0",
   author: "HaloCord (from TestCord's FakeFriends)",
)]
impl Plugin for FakeFriends {
    async fn init() -> Result<(), String> {
        let all = Filter {
            channel: None,
            guild: None,
            author: None,
        };
        let ready =
            subscribe(READY, Event::Ready.name(), all).map_err(|err| err.name().to_owned())?;
        STATE.with_borrow_mut(|state| {
            state.hooks = vec![ready];
            state.list = load_list();
        });
        place_row(Options::load().menu_row);
        if current_user().is_some() {
            replay();
        }
        Ok(())
    }

    async fn setting_changed(key: OptionsKey, settings: Options) {
        match key {
            OptionsKey::MenuRow => place_row(settings.menu_row),
            OptionsKey::Clear if settings.clear.trim().eq_ignore_ascii_case("yes") => {
                let gone = STATE.with_borrow_mut(|state| std::mem::take(&mut state.list));
                for (id, fake) in &gone {
                    let _ = enqueue(
                        Event::RelationshipRemove.name(),
                        &logic::removal(*id, fake.kind),
                    );
                }
                save_list(&BTreeMap::new());
                toast(&format!("Fake Friends: took {} off the list", gone.len()));
            }
            _ => {}
        }
    }

    async fn gateway_event(tag: u32, _payload: &Payload) {
        if tag == READY {
            replay();
        }
    }

    fn menu_action_visible(_tag: u32, target: MenuTarget, id: u64) -> bool {
        target == MenuTarget::User && current_user() != Some(id)
    }

    fn menu_children(_tag: u32, _target: MenuTarget, id: u64) -> Vec<Choice> {
        logic::rows(on_list(id))
            .into_iter()
            .map(|label| Choice {
                label: label.to_owned(),
                icon: None,
                danger: false,
            })
            .collect()
    }

    async fn menu_action(_tag: u32, child: Option<u32>, target: MenuTarget, id: u64) {
        if target != MenuTarget::User || current_user() == Some(id) {
            return;
        }
        if let Some(kind) = on_list(id) {
            STATE.with_borrow_mut(|state| {
                state.list.remove(&id);
                save_list(&state.list);
            });
            if let Err(err) = enqueue(Event::RelationshipRemove.name(), &logic::removal(id, kind)) {
                write(
                    Level::Warn,
                    &format!("could not remove {id}: {}", err.name()),
                );
            }
            return;
        }
        let kind = if child == Some(1) {
            Kind::Request
        } else {
            Kind::Friend
        };
        let fake = Fake {
            kind,
            user: user_json(id).await,
        };
        let payload = logic::relationship(id, &fake, &since());
        STATE.with_borrow_mut(|state| {
            state.list.insert(id, fake);
            save_list(&state.list);
        });
        if let Err(err) = enqueue(Event::RelationshipAdd.name(), &payload) {
            write(Level::Warn, &format!("could not add {id}: {}", err.name()));
            toast("Fake Friends: Discord is not connected yet; they show after the next start");
        }
    }
}
