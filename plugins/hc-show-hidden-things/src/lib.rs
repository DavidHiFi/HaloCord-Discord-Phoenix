//! Show Hidden Things: shows what Discord keeps to moderators or leaves off the screen.
//!
//! People in a timeout get a note beside their name with the time left, and servers with
//! invites paused say so in their tooltip. Both come from what Discord already loaded.

mod logic;

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
};

use sunbird::plugin::{
    host::{defer, now},
    json::Value,
    stores::{Cell, sql},
    ui::{Decorator, Piece, Rendered, current_place, decorate},
};
use sunbird_sdk::Decoration;

#[derive(sunbird_sdk::Settings)]
struct Options {
    #[setting(
        key = "timeouts",
        title = "Timeouts",
        description = "Show a note beside the names of people in a timeout, with the time left",
        default = true
    )]
    timeouts: bool,
    #[setting(
        key = "invitesPaused",
        title = "Paused invites",
        description = "Say in a server's tooltip when its invites are paused",
        default = true
    )]
    invites_paused: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Tag)]
enum Hook {
    Names,
    Servers,
}

/// How long a lookup holds before the store is read again.
const KEEP_MS: u64 = 60_000;
const MAX_QUEUE: usize = 200;
const AMBER: u32 = 0xFFF0_B232;
const GREY: u32 = 0xFFB5_BAC1;

const TIMEOUT: &str = "SELECT json_extract(CAST(v AS TEXT), '$.communication_disabled_until')
   FROM members WHERE k = printf('%020d:%020d', ?1, ?2)";
const FEATURES: &str = "SELECT json_extract(CAST(v AS TEXT), '$.features')
   FROM guilds WHERE k = printf('%020d', ?1)";

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Member(u64, u64),
    Server(u64),
}

#[derive(Default)]
struct State {
    /// What each lookup found: a timeout's end, or 1 for a server with invites paused. 0 is none.
    found: HashMap<Key, (u64, u64)>,
    queue: VecDeque<Key>,
    reading: bool,
    decorators: Vec<(Hook, Decorator)>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn cell_text(cell: Option<&Cell>) -> Option<String> {
    match cell? {
        Cell::Text(text) => Some(text.clone()),
        Cell::Blob(bytes) => String::from_utf8(bytes.clone()).ok(),
        _ => None,
    }
}

async fn first_text(query: &str, args: Vec<String>) -> Option<String> {
    let rows = sql(query.to_owned(), args).await.ok()?.rows;
    cell_text(rows.first()?.first())
}

async fn read(key: Key) -> u64 {
    match key {
        Key::Member(guild, user) => first_text(TIMEOUT, vec![guild.to_string(), user.to_string()])
            .await
            .and_then(|until| logic::parse_time(&until))
            .unwrap_or(0),
        Key::Server(guild) => {
            let features = first_text(FEATURES, vec![guild.to_string()]).await;
            let paused = features
                .and_then(|text| Value::parse(&text))
                .is_some_and(|list| {
                    list.items()
                        .iter()
                        .any(|feature| feature.text().as_deref() == Some(logic::INVITES_DISABLED))
                });
            u64::from(paused)
        }
    }
}

fn redraw(hook: Hook, id: u64) {
    STATE.with_borrow(|state| {
        for (_, decorator) in state.decorators.iter().filter(|(of, _)| *of == hook) {
            decorator.invalidate(Some(id));
        }
    });
}

async fn drain() {
    if STATE.with_borrow_mut(|state| std::mem::replace(&mut state.reading, true)) {
        return;
    }
    while let Some(key) = STATE.with_borrow_mut(|state| state.queue.pop_front()) {
        let value = read(key).await;
        let before = STATE.with_borrow_mut(|state| state.found.insert(key, (value, now())));
        if before.map(|(old, _)| old) != Some(value) {
            match key {
                Key::Member(_, user) => redraw(Hook::Names, user),
                Key::Server(guild) => redraw(Hook::Servers, guild),
            }
        }
    }
    STATE.with_borrow_mut(|state| state.reading = false);
}

/// What is known for `key`, asking the store when it is missing or old.
fn lookup(key: Key, hook: Hook, id: u64) -> Option<u64> {
    let (value, ask) = STATE.with_borrow_mut(|state| {
        let (value, fresh) = match state.found.get(&key) {
            Some(&(value, at)) => (Some(value), now().saturating_sub(at) < KEEP_MS),
            None => (None, false),
        };
        let ask = !fresh && state.queue.len() < MAX_QUEUE && !state.queue.contains(&key);
        if ask {
            state.queue.push_back(key);
        }
        (value, ask)
    });
    if ask {
        defer(hook.into(), id);
    }
    value
}

fn place(options: &Options) {
    let mut decorators = Vec::new();
    let mut add = |hook: Hook, place: Decoration| {
        if let Ok(decorator) = decorate(hook.into(), place.name(), 0) {
            decorators.push((hook, decorator));
        }
    };
    if options.timeouts {
        add(Hook::Names, Decoration::AuthorName);
        add(Hook::Names, Decoration::MemberName);
    }
    if options.invites_paused {
        add(Hook::Servers, Decoration::ServerTooltip);
    }
    STATE.with_borrow_mut(|state| state.decorators = decorators);
}

fn piece(text: String, color: u32) -> Rendered {
    Rendered {
        pieces: vec![Piece {
            text,
            color: Some(color),
            icons: vec![],
        }],
        tint: None,
    }
}

struct ShowHiddenThings;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   tags: Hook,
   grants: [gateway],
   description: "Shows who is in a timeout and which servers have invites paused",
   version: "0.1.0",
   author: "HaloCord (from Vencord's ShowHiddenThings by Ven and Dolfies)",
)]
impl Plugin for ShowHiddenThings {
    async fn init() -> Result<(), String> {
        place(&Options::load());
        Ok(())
    }

    async fn setting_changed(_key: OptionsKey, settings: Options) {
        place(&settings);
    }

    fn render(tag: Hook, id: u64) -> Option<Rendered> {
        match tag {
            Hook::Names => {
                let guild = current_place().guild?;
                let until = lookup(Key::Member(guild, id), tag, id)?;
                let left = logic::left(until, now())?;
                Some(piece(format!(" Timed out, {left} left"), AMBER))
            }
            Hook::Servers => (lookup(Key::Server(id), tag, id)? == 1)
                .then(|| piece("Invites paused".to_owned(), GREY)),
        }
    }

    async fn deferred(_tag: Hook, _id: u64) {
        drain().await;
    }
}
