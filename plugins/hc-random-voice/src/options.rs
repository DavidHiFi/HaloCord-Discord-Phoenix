use std::cell::Cell;

use crate::{
    logic::{Filters, Operation, Servers, server_key},
    sunbird::plugin::{
        host::current_user,
        settings::{self, Kind, Select, Spec, SwitchSpec, Value},
        storage,
    },
};

pub const BUTTON: &str = "button";
pub const EDIT_SERVERS: &str = "chooseServers";
pub const PICK_CHANNEL: &str = "pickChannel";
const LEGACY_SERVERS: &str = "servers";
const PEOPLE_COMPARE: &str = "userAmountOperation";
const PEOPLE: &str = "userAmount";
const SPACES_COMPARE: &str = "spacesLeftOperation";
const SPACES: &str = "spacesLeft";
const LIMIT_COMPARE: &str = "vcLimitOperation";
const LIMIT: &str = "vcLimit";
const AVOID_AFK: &str = "avoidAfk";

thread_local! {
   static LEGACY_RESTRICTED: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Comparison {
    #[choice(value = "<", label = "More than")]
    More,
    #[choice(value = ">", label = "Less than")]
    Less,
    #[choice(value = "==", label = "Equal to")]
    Equal,
}

impl From<Comparison> for Operation {
    fn from(value: Comparison) -> Self {
        match value {
            Comparison::More => Self::More,
            Comparison::Less => Self::Less,
            Comparison::Equal => Self::Equal,
        }
    }
}

pub fn define() {
    let compare = || {
        Kind::Select(Select {
            options: Comparison::choices(),
            default: Comparison::More.as_str().to_owned(),
        })
    };
    let switch = || {
        Kind::Switch(SwitchSpec {
            default: true,
            holds: None,
        })
    };
    let spec = |key: &str, title: &str, description: &str, kind| Spec {
        key: key.to_owned(),
        title: title.to_owned(),
        description: Some(description.to_owned()),
        kind,
    };
    let mut specs = vec![
        spec(
            PICK_CHANNEL,
            "Pick a channel",
            "Show a suggested voice channel and ask before joining.",
            Kind::Button(None),
        ),
        spec(
            EDIT_SERVERS,
            "Choose servers",
            "Tick the servers Random Voice can use for this account.",
            Kind::Button(None),
        ),
        spec(
            BUTTON,
            "Show dice button",
            "Show Random Voice beside the account controls.",
            switch(),
        ),
        spec(
            PEOPLE_COMPARE,
            "Compare people",
            "Choose how to compare the number of people in the channel.",
            compare(),
        ),
        spec(
            PEOPLE,
            "People in the channel",
            "Set the number of people to compare, from 0 to 99.",
            Kind::Number(3.0),
        ),
        spec(
            SPACES_COMPARE,
            "Compare free spots",
            "Choose how to compare the number of free spots.",
            compare(),
        ),
        spec(
            SPACES,
            "Free spots",
            "Set the number of free spots to compare, from 0 to 99.",
            Kind::Number(3.0),
        ),
        spec(
            LIMIT_COMPARE,
            "Compare channel capacity",
            "Choose how to compare the channel's total capacity.",
            compare(),
        ),
        spec(
            LIMIT,
            "Channel capacity",
            "Set the capacity to compare. For these filters, unlimited counts as 99.",
            Kind::Number(5.0),
        ),
        spec(
            AVOID_AFK,
            "Skip AFK channels",
            "Skip the channel a server uses for idle people.",
            switch(),
        ),
    ];
    // The SDK only reads defined settings. Mask the old list while testing for
    // a restriction, then remove the field. Its IDs are never imported.
    specs.push(Spec {
        key: LEGACY_SERVERS.to_owned(),
        title: "Old server selection".to_owned(),
        description: None,
        kind: Kind::Secret(String::new()),
    });
    settings::define(&specs);
    LEGACY_RESTRICTED.set(matches!(
       settings::get(LEGACY_SERVERS),
       Value::Text(text) if !text.trim().is_empty()
    ));
    let _ = specs.pop();
    settings::define(&specs);
}

pub fn server_setting(user: u64) -> Option<String> {
    storage::get(&server_key(user))
}

pub fn saved_servers(selection: Option<&str>) -> Option<Servers> {
    Servers::saved(selection, LEGACY_RESTRICTED.get())
}

pub fn save_servers(user: u64, selection: &Servers) -> bool {
    current_user() == Some(user) && storage::set(&server_key(user), &selection.stored()).is_ok()
}

pub fn button() -> bool {
    !matches!(settings::get(BUTTON), Value::Switch(false))
}

pub fn filters(user: u64) -> Option<Filters> {
    if current_user() != Some(user) {
        return None;
    }
    Some(Filters {
        servers: saved_servers(server_setting(user).as_deref())?,
        people: (comparison(PEOPLE_COMPARE), threshold(PEOPLE)?),
        spaces: (comparison(SPACES_COMPARE), threshold(SPACES)?),
        limit: (comparison(LIMIT_COMPARE), threshold(LIMIT)?),
        avoid_afk: !matches!(settings::get(AVOID_AFK), Value::Switch(false)),
    })
}

fn comparison(key: &str) -> Operation {
    match settings::get(key) {
        Value::Text(text) => text.parse::<Comparison>().unwrap_or(Comparison::More),
        _ => Comparison::More,
    }
    .into()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "checked whole numbers"
)]
fn threshold(key: &str) -> Option<u64> {
    let Value::Number(value) = settings::get(key) else {
        return None;
    };
    ((0.0..=99.0).contains(&value) && value.fract() == 0.0).then_some(value as u64)
}
