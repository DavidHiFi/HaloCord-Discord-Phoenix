//! Reads only the front account's Phoenix cache through Sunbird's store API.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    logic::{Membership, Overwrite, Scope},
    sunbird::plugin::{
        json::{Kind, Value},
        stores::{Cell, sql},
    },
};

// The store can retain the previous account's database briefly after a switch.
const ACCOUNT: &str =
    "(SELECT CAST(json_extract(CAST(v AS TEXT), '$.id') AS TEXT) FROM meta WHERE k = 'me') = ?";

pub struct Channel {
    pub guild: u64,
    pub id: u64,
    pub name: String,
    pub limit: u64,
    pub overwrites: Vec<Overwrite>,
}

pub struct Guild {
    pub name: String,
    pub afk: Option<u64>,
    pub membership: Membership,
}

/// Lists the named servers in this account's cache that have a membership
/// record.
pub async fn guild_names(user: u64) -> Result<Vec<(u64, String)>, ()> {
    let query = format!(
        "SELECT g.k, COALESCE(json_extract(CAST(g.v AS TEXT), '$.properties.name'), \
       json_extract(CAST(g.v AS TEXT), '$.name')) FROM guilds AS g JOIN members AS m ON m.k = g.k \
       || ':' || ? WHERE {ACCOUNT}"
    );
    let rows = sql(query, vec![format!("{user:020}"), user.to_string()])
        .await
        .map_err(|_| ())?
        .rows;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let [Cell::Text(key), Cell::Text(name)] = row.as_slice() else {
                return None;
            };
            let id = key.parse().ok().filter(|&id| id != 0)?;
            Some((id, clean_label(name)?))
        })
        .collect())
}

pub async fn channels(user: u64) -> Result<Vec<Channel>, ()> {
    let query = format!(
        "SELECT k, CAST(v AS TEXT) FROM channels WHERE {ACCOUNT} AND json_extract(CAST(v AS TEXT), \
       '$.type') = 2"
    );
    let rows = sql(query, vec![user.to_string()])
        .await
        .map_err(|_| ())?
        .rows;
    Ok(rows.iter().filter_map(|row| channel(row)).collect())
}

pub async fn channel_by_id(user: u64, guild: u64, id: u64) -> Option<Channel> {
    let query = format!("SELECT k, CAST(v AS TEXT) FROM channels WHERE k = ? AND {ACCOUNT}");
    let rows = sql(
        query,
        vec![format!("{guild:020}:{id:020}"), user.to_string()],
    )
    .await
    .ok()?
    .rows;
    channel(rows.first()?)
}

pub async fn guild(user: u64, id: u64) -> Option<Guild> {
    let query = format!(
        "SELECT CAST(g.v AS TEXT), CAST(m.v AS TEXT), julianday(json_extract(CAST(m.v AS TEXT), \
       '$.communication_disabled_until')) <= julianday('now') FROM guilds AS g JOIN members AS m \
       ON m.k = ? WHERE g.k = ? AND {ACCOUNT}"
    );
    let args = vec![
        format!("{id:020}:{user:020}"),
        format!("{id:020}"),
        user.to_string(),
    ];
    let rows = sql(query, args).await.ok()?.rows;
    let [Cell::Text(guild), Cell::Text(member), timeout_expired] = rows.first()?.as_slice() else {
        return None;
    };
    let guild = Value::parse(guild)?;
    let member = Value::parse(member)?;
    let properties = guild.get("properties");
    let about = |key| {
        properties
            .as_ref()
            .and_then(|value| value.get(key))
            .or_else(|| guild.get(key))
    };
    let blocked = flag(&guild, "unavailable")?
        || flag(&member, "pending")?
        || member
            .get("communication_disabled_until")
            .is_some_and(|value| {
                value.kind() != Kind::Null && !matches!(timeout_expired, Cell::Integer(1))
            });
    let mut roles = BTreeMap::new();
    for role in list(&guild, "roles")? {
        let role_id = snowflake(&role.get("id")?)?;
        if roles
            .insert(role_id, role.get("permissions")?.unsigned()?)
            .is_some()
        {
            return None;
        }
    }
    Some(Guild {
        name: label(&about("name")?)?,
        afk: match about("afk_channel_id") {
            Some(value) if value.kind() != Kind::Null => {
                let id = value.unsigned()?;
                (id != 0).then_some(id)
            }
            _ => None,
        },
        membership: Membership {
            owner: snowflake(&about("owner_id")?)?,
            my_roles: list(&member, "roles")?
                .iter()
                .map(snowflake)
                .collect::<Option<Vec<_>>>()?,
            roles,
            blocked,
        },
    })
}

fn channel(row: &[Cell]) -> Option<Channel> {
    let [Cell::Text(key), Cell::Text(data)] = row else {
        return None;
    };
    let (guild, id) = key.split_once(':')?;
    let (guild, id) = (guild.parse::<u64>().ok()?, id.parse::<u64>().ok()?);
    let data = Value::parse(data)?;
    if guild == 0
        || id == 0
        || data.get("type")?.unsigned()? != 2
        || flag(&data, "nsfw")?
        || snowflake(&data.get("id")?)? != id
        || data
            .get("guild_id")
            .is_some_and(|value| snowflake(&value) != Some(guild))
    {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut overwrites = Vec::new();
    for entry in list(&data, "permission_overwrites")? {
        let kind = entry.get("type")?.unsigned()?;
        let id = snowflake(&entry.get("id")?)?;
        if !seen.insert((kind, id)) {
            return None;
        }
        overwrites.push(Overwrite {
            id,
            scope: match kind {
                0 => Scope::Role,
                1 => Scope::Member,
                _ => return None,
            },
            allow: entry.get("allow")?.unsigned()?,
            deny: entry.get("deny")?.unsigned()?,
        });
    }
    Some(Channel {
        guild,
        id,
        name: label(&data.get("name")?)?,
        limit: data
            .get("user_limit")?
            .unsigned()
            .filter(|&limit| limit <= 99)?,
        overwrites,
    })
}

fn label(value: &Value) -> Option<String> {
    clean_label(&value.text()?)
}

fn clean_label(text: &str) -> Option<String> {
    let label: String = text
        .chars()
        .filter(|&c| {
            !c.is_control() && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
        .take(100)
        .collect();
    (!label.trim().is_empty()).then_some(label)
}

fn snowflake(value: &Value) -> Option<u64> {
    value.unsigned().filter(|&id| id != 0)
}

fn flag(value: &Value, key: &str) -> Option<bool> {
    value.get(key).map_or(Some(false), |flag| flag.boolean())
}

fn list(value: &Value, key: &str) -> Option<Vec<Value>> {
    let list = value.get(key)?;
    (list.kind() == Kind::Array).then(|| list.items())
}
