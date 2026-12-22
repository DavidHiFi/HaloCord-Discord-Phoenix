//! The gateway payloads and saved list behind made-up friends, with no Sunbird calls, so it tests
//! on the host.

use std::collections::BTreeMap;

/// What someone is on the made-up list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Friend,
    Request,
}

impl Kind {
    /// Discord's relationship type: 1 a friend, 3 an incoming friend request.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Friend => 1,
            Self::Request => 3,
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Friend => "friend",
            Self::Request => "request",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "friend" => Some(Self::Friend),
            "request" => Some(Self::Request),
            _ => None,
        }
    }
}

/// One person on the list: what they are and their user object as JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fake {
    pub kind: Kind,
    pub user: String,
}

/// A `RELATIONSHIP_ADD` payload for `id` as `kind`, carrying `user` (a JSON object) and `since`
/// (an ISO time).
#[must_use]
pub fn relationship(id: u64, fake: &Fake, since: &str) -> String {
    format!(
        "{{\"id\":\"{id}\",\"type\":{},\"nickname\":null,\"since\":\"{since}\",\"user\":{},\"user_id\":\"{id}\",\"should_notify\":false}}",
        fake.kind.code(),
        fake.user
    )
}

/// A `RELATIONSHIP_REMOVE` payload for `id`.
#[must_use]
pub fn removal(id: u64, kind: Kind) -> String {
    format!(
        "{{\"id\":\"{id}\",\"type\":{},\"nickname\":null}}",
        kind.code()
    )
}

/// The saved list as one JSON object keyed by user id.
#[must_use]
pub fn encode(list: &BTreeMap<u64, Fake>) -> String {
    let rows: Vec<String> = list
        .iter()
        .map(|(id, fake)| {
            format!(
                "\"{id}\":{{\"kind\":\"{}\",\"user\":{}}}",
                fake.kind.name(),
                fake.user
            )
        })
        .collect();
    format!("{{{}}}", rows.join(","))
}

/// The smallest user object Discord needs to list someone, for when the cache has none.
#[must_use]
pub fn bare_user(id: u64) -> String {
    format!(
        "{{\"id\":\"{id}\",\"username\":\"{id}\",\"global_name\":null,\"avatar\":null,\"discriminator\":\"0\"}}"
    )
}

/// The submenu rows for someone: removal when they are on the list, else the two ways to add.
#[must_use]
pub fn rows(on_list: Option<Kind>) -> Vec<&'static str> {
    match on_list {
        Some(Kind::Friend) => vec!["Remove made-up friend"],
        Some(Kind::Request) => vec!["Remove made-up request"],
        None => vec!["Add as a made-up friend", "Add as a made-up friend request"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_relationship_payloads() {
        let fake = Fake {
            kind: Kind::Request,
            user: bare_user(7),
        };
        let made = relationship(7, &fake, "2026-12-11T00:00:00.000Z");
        assert!(made.starts_with("{\"id\":\"7\",\"type\":3,"));
        assert!(made.contains("\"user\":{\"id\":\"7\""));
        assert_eq!(
            removal(7, Kind::Friend),
            "{\"id\":\"7\",\"type\":1,\"nickname\":null}"
        );
    }

    #[test]
    fn saves_the_list_as_one_object() {
        let mut list = BTreeMap::new();
        list.insert(
            2,
            Fake {
                kind: Kind::Friend,
                user: "{}".into(),
            },
        );
        list.insert(
            1,
            Fake {
                kind: Kind::Request,
                user: "{\"id\":\"1\"}".into(),
            },
        );
        assert_eq!(
            encode(&list),
            "{\"1\":{\"kind\":\"request\",\"user\":{\"id\":\"1\"}},\"2\":{\"kind\":\"friend\",\"user\":{}}}"
        );
        assert_eq!(encode(&BTreeMap::new()), "{}");
    }

    #[test]
    fn kinds_round_trip() {
        for kind in [Kind::Friend, Kind::Request] {
            assert_eq!(Kind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(Kind::from_name("blocked"), None);
    }

    #[test]
    fn offers_the_right_rows() {
        assert_eq!(rows(None).len(), 2);
        assert_eq!(rows(Some(Kind::Friend)), vec!["Remove made-up friend"]);
    }
}
