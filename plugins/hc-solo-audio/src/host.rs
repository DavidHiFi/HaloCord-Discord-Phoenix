use std::collections::{BTreeMap, BTreeSet};

use crate::{
    logic::{
        Account, Call, CallKey, CallTracker, Change, Group, Guard, Journal, LocalVolume, Problem,
    },
    sunbird::plugin::{
        host::current_user,
        json::{Kind, Value},
        storage,
        stores::{Cell, sql},
        voice,
    },
};

pub struct Audio {
    pub account: Account,
}

impl Audio {
    pub fn check(&self) -> Result<(), Problem> {
        self.account
            .matches(
                current_user(),
                crate::ACCOUNT_EPOCH.with(std::cell::Cell::get),
            )
            .then_some(())
            .ok_or(Problem::AccountChanged)
    }

    pub fn check_call(&self, key: CallKey) -> Result<(), Problem> {
        self.check()?;
        (crate::VOICE.with_borrow(CallTracker::key) == Some(key))
            .then_some(())
            .ok_or(Problem::StaleTarget)
    }

    async fn call_key(&self) -> Result<Option<CallKey>, Problem> {
        self.check()?;
        let epoch = crate::VOICE.with_borrow(CallTracker::epoch);
        let state = voice::state().await;
        self.check()?;
        let channel = match state {
            Ok(state) => state.channel.filter(|_| state.connected),
            Err(voice::VoiceError::NotConnected) => None,
            Err(_) => return Err(Problem::Voice),
        };
        crate::VOICE.with_borrow_mut(|voice| {
            if voice.epoch() != epoch {
                return Err(Problem::StaleTarget);
            }
            voice.observe(channel);
            Ok(voice.key())
        })
    }

    async fn roster(&self, key: CallKey) -> Result<Call, Problem> {
        self.check_call(key)?;
        let revision = crate::VOICE.with_borrow(CallTracker::revision);
        let people = voice::participants(Some(key.channel)).await;
        self.check_call(key)?;
        let people = people.map_err(|_| Problem::Voice)?;
        if self.call_key().await? != Some(key) {
            return Err(Problem::StaleTarget);
        }
        let call = Call::new(
            key,
            self.account.owner,
            people.into_iter().map(|peer| peer.user),
        );
        crate::VOICE.with_borrow_mut(|voice| {
            if voice.revision() != revision {
                return Err(Problem::StaleTarget);
            }
            voice.seed_roster(&call.peers);
            Ok(call)
        })
    }

    pub async fn call(&self) -> Result<Option<Call>, Problem> {
        match self.call_key().await? {
            Some(key) => self.roster(key).await.map(Some),
            None => Ok(None),
        }
    }
}

impl LocalVolume for Audio {
    async fn read(&mut self, user: u64) -> Result<u32, Problem> {
        self.check()?;
        let result = voice::local_volume(user).await.map_err(|_| Problem::Voice);
        self.check()?;
        result
    }

    async fn validate(&self, guard: &Guard, peer: Option<u64>) -> Result<(), Problem> {
        guard
            .accepts(&self.roster(guard.key).await?, peer)
            .then_some(())
            .ok_or(Problem::StaleTarget)
    }

    async fn set(&mut self, user: u64, volume: u32) -> Result<(), Problem> {
        self.check()?;
        let result = voice::set_local_volume(user, volume).await;
        self.check()?;
        result.map_err(|_| Problem::Voice)
    }

    fn save(&mut self, journal: &Journal) -> Result<(), Problem> {
        let rows = journal
            .iter()
            .map(|(user, change)| match change.previous {
                Some(previous) => {
                    format!("[{user},{},{},{previous}]", change.before, change.applied)
                }
                None => format!("[{user},{},{}]", change.before, change.applied),
            })
            .collect::<Vec<_>>()
            .join(",");
        // Sunbird accepts the intent before the volume write and saves it
        // asynchronously.
        storage::set(
            &format!("recovery-{}", self.account.owner),
            &format!("[{rows}]"),
        )
        .map_err(|_| Problem::Storage)
    }
}

pub fn observe_voice(owner: u64, update: &Value) {
    let Some(user) = update.get("user_id") else {
        return;
    };
    let Some(channel) = update.get("channel_id") else {
        return;
    };
    let Some(user) = user.unsigned().filter(|&user| user != 0) else {
        return;
    };
    let channel = if channel.kind() == Kind::Null {
        None
    } else if let Some(channel) = channel.unsigned().filter(|&channel| channel != 0) {
        Some(channel)
    } else {
        return;
    };
    crate::VOICE.with_borrow_mut(|voice| {
        if user == owner {
            voice.observe(channel);
        } else {
            voice.observe_peer(user, channel);
        }
    });
}

fn rows(key: &str) -> Result<Vec<Value>, Problem> {
    let Some(json) = storage::get(key) else {
        return Ok(Vec::new());
    };
    let value = Value::parse(&json)
        .filter(|value| matches!(value.kind(), Kind::Array))
        .ok_or(Problem::Storage)?;
    Ok(value.items())
}

pub fn journal(owner: u64) -> Result<Journal, Problem> {
    let mut journal = Journal::new();
    for row in rows(&format!("recovery-{owner}"))? {
        let fields = row.items();
        let (user, before, applied, previous) = match fields.as_slice() {
            [user, before, applied] => (user, before, applied, None),
            [user, before, applied, previous] => (user, before, applied, Some(previous)),
            _ => return Err(Problem::Storage),
        };
        let user = user
            .unsigned()
            .filter(|&id| id != 0 && id != owner)
            .ok_or(Problem::Storage)?;
        let volume = |value: &Value| {
            value
                .unsigned()
                .filter(|&value| value < 200)
                .and_then(|value| u32::try_from(value).ok())
                .ok_or(Problem::Storage)
        };
        let before = volume(before)?;
        let applied = volume(applied)?;
        let previous = previous.map(volume).transpose()?;
        if applied >= before || previous.is_some_and(|old| old >= before || old == applied) {
            return Err(Problem::Storage);
        }
        if journal
            .insert(
                user,
                Change {
                    before,
                    applied,
                    previous,
                },
            )
            .is_some()
        {
            return Err(Problem::Storage);
        }
    }
    Ok(journal)
}

pub fn groups(owner: u64) -> Result<Vec<Group>, Problem> {
    rows(&format!("groups-{owner}"))?
        .into_iter()
        .map(|row| {
            let [id, name, members, volume]: [_; 4] =
                row.items().try_into().map_err(|_| Problem::Storage)?;
            let id = id
                .unsigned()
                .filter(|id| *id != 0)
                .ok_or(Problem::Storage)?;
            let name = name.text().ok_or(Problem::Storage)?;
            let volume = volume
                .unsigned()
                .filter(|value| *value <= 200)
                .and_then(|value| u32::try_from(value).ok())
                .ok_or(Problem::Storage)?;
            if !matches!(members.kind(), Kind::Array) {
                return Err(Problem::Storage);
            }
            let members = members
                .items()
                .into_iter()
                .filter_map(|value| value.unsigned())
                .filter(|user| *user != 0 && *user != owner)
                .collect();
            Ok(Group {
                id,
                name,
                members,
                volume,
            })
        })
        .collect()
}

pub fn save_groups(owner: u64, groups: &[Group]) -> Result<(), Problem> {
    let rows = groups
        .iter()
        .map(|group| {
            let name = group.name.replace('\\', "\\\\").replace('"', "\\\"");
            let members = group
                .members
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            format!("[{},\"{name}\",[{members}],{}]", group.id, group.volume)
        })
        .collect::<Vec<_>>()
        .join(",");
    storage::set(&format!("groups-{owner}"), &format!("[{rows}]")).map_err(|_| Problem::Storage)
}

fn user(cell: &Cell) -> Option<u64> {
    match cell {
        Cell::Text(text) => text.parse().ok(),
        Cell::Integer(id) => u64::try_from(*id).ok(),
        _ => None,
    }
}

pub async fn names(peers: &BTreeSet<u64>) -> BTreeMap<u64, String> {
    let mut names = BTreeMap::new();
    let peers: Vec<_> = peers.iter().copied().collect();
    for chunk in peers.chunks(200) {
        let marks = vec!["?"; chunk.len()].join(",");
        let query = format!(
            "SELECT k, COALESCE(NULLIF(json_extract(CAST(v AS TEXT), '$.global_name'), ''),
          json_extract(CAST(v AS TEXT), '$.username')) FROM users WHERE k IN ({marks})"
        );
        let ids = chunk.iter().map(|id| format!("{id:020}")).collect();
        if let Ok(result) = sql(query, ids).await {
            for row in result.rows {
                if let [key, Cell::Text(name)] = row.as_slice()
                    && let Some(id) = user(key)
                {
                    names.insert(id, name.clone());
                }
            }
        }
    }
    names
}

pub async fn friends(peers: &BTreeSet<u64>) -> Result<BTreeSet<u64>, Problem> {
    let mut friends = BTreeSet::new();
    let peers: Vec<_> = peers.iter().copied().collect();
    for chunk in peers.chunks(200) {
        let marks = vec!["?"; chunk.len()].join(",");
        let query = format!(
            "SELECT k FROM relationships
          WHERE k IN ({marks}) AND json_extract(CAST(v AS TEXT), '$.type') = 1"
        );
        let ids = chunk.iter().map(|id| format!("{id:020}")).collect();
        let result = sql(query, ids).await.map_err(|_| Problem::Voice)?;
        friends.extend(
            result
                .rows
                .iter()
                .filter_map(|row| row.first().and_then(user)),
        );
    }
    Ok(friends)
}
