//! Disguise's plain parts: the borrowed look, where its picture lives, how it is saved and which
//! menu rows a person gets.

use std::{collections::BTreeMap, fmt::Write};

/// The look one person is shown with: another person's name and picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub id: u64,
    pub username: String,
    pub global_name: Option<String>,
    pub avatar: Option<String>,
}

impl Look {
    /// The name Discord shows: the display name, else the username.
    pub fn shown_name(&self) -> &str {
        self.global_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&self.username)
    }

    /// The picture's link on Discord's own picture server.
    pub fn avatar_url(&self) -> String {
        match self.avatar.as_deref() {
            Some(hash) if !hash.is_empty() => {
                let kind = if hash.starts_with("a_") { "gif" } else { "png" };
                format!(
                    "https://cdn.discordapp.com/avatars/{}/{hash}.{kind}?size=256",
                    self.id
                )
            }
            _ => format!(
                "https://cdn.discordapp.com/embed/avatars/{}.png",
                (self.id >> 22) % 6
            ),
        }
    }
}

/// Escapes `text` as a JSON string, quotes included.
pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn optional(text: Option<&str>) -> String {
    text.map_or_else(|| "null".to_owned(), quoted)
}

/// One look as saved JSON.
pub fn encode_look(look: &Look) -> String {
    format!(
        "{{\"id\":\"{}\",\"username\":{},\"global_name\":{},\"avatar\":{}}}",
        look.id,
        quoted(&look.username),
        optional(look.global_name.as_deref()),
        optional(look.avatar.as_deref()),
    )
}

/// Everyone in disguise, as saved JSON keyed by the disguised person.
pub fn encode(disguises: &BTreeMap<u64, Look>) -> String {
    let body: Vec<String> = disguises
        .iter()
        .map(|(id, look)| format!("\"{id}\":{}", encode_look(look)))
        .collect();
    format!("{{{}}}", body.join(","))
}

/// What a menu row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// Remember this person's look to lend to others.
    Pick,
    /// Show this person with the remembered look.
    Wear(String),
    /// Show this person as they really are again.
    TakeOff,
}

impl Row {
    pub fn label(&self) -> String {
        match self {
            Self::Pick => "Copy this look".to_owned(),
            Self::Wear(name) => format!("Show them as {name}"),
            Self::TakeOff => "Remove disguise".to_owned(),
        }
    }
}

/// The rows the menu on `person` gets.
pub fn rows(person: u64, picked: Option<&Look>, disguised: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    if disguised {
        rows.push(Row::TakeOff);
    }
    match picked {
        Some(look) if look.id != person => rows.push(Row::Wear(look.shown_name().to_owned())),
        _ => {}
    }
    if picked.is_none_or(|look| look.id != person) {
        rows.push(Row::Pick);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(id: u64, avatar: Option<&str>) -> Look {
        Look {
            id,
            username: "sam".to_owned(),
            global_name: Some("Sam \"S\"".to_owned()),
            avatar: avatar.map(str::to_owned),
        }
    }

    #[test]
    fn finds_the_picture() {
        assert_eq!(
            look(7, Some("abc")).avatar_url(),
            "https://cdn.discordapp.com/avatars/7/abc.png?size=256"
        );
        assert_eq!(
            look(7, Some("a_abc")).avatar_url(),
            "https://cdn.discordapp.com/avatars/7/a_abc.gif?size=256"
        );
        assert_eq!(
            look(5 << 22, None).avatar_url(),
            "https://cdn.discordapp.com/embed/avatars/5.png"
        );
    }

    #[test]
    fn saves_names_safely() {
        let mut all = BTreeMap::new();
        all.insert(1, look(2, None));
        assert_eq!(
            encode(&all),
            r#"{"1":{"id":"2","username":"sam","global_name":"Sam \"S\"","avatar":null}}"#
        );
        assert_eq!(look(2, None).shown_name(), "Sam \"S\"");
    }

    #[test]
    fn offers_the_right_rows() {
        let sam = look(2, None);
        assert_eq!(rows(1, None, false), vec![Row::Pick]);
        assert_eq!(
            rows(1, Some(&sam), false),
            vec![Row::Wear("Sam \"S\"".to_owned()), Row::Pick]
        );
        assert_eq!(rows(2, Some(&sam), false), Vec::<Row>::new());
        assert_eq!(rows(1, Some(&sam), true)[0], Row::TakeOff);
    }
}
