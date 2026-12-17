//! The saved lists, and what Discord's own store says about you.

use crate::{
   logic::{
      self,
      Emoji,
      Kind,
      Preset,
      Status,
   },
   sunbird::plugin::{
      host::current_user,
      json::Value,
      settings,
      stores::{
         Cell,
         sql,
      },
   },
};

fn text(value: &Value, key: &str) -> Option<String> {
   value.get(key)?.text().filter(|text| !text.is_empty())
}

fn emoji(value: &Value) -> Option<Emoji> {
   Some(Emoji {
      name:     text(value, "emojiName")?,
      id:       text(value, "emojiId").and_then(|id| id.parse().ok()).unwrap_or(0),
      animated: value.get("animated").and_then(|animated| animated.boolean()).unwrap_or(false),
   })
}

pub fn statuses(raw: &str) -> Vec<Status> {
   if !raw.trim_start().starts_with('[') {
      return logic::lines(raw);
   }
   let list = Value::parse(raw).map(|list| list.items()).unwrap_or_default();
   list
      .iter()
      .map(|item| Status {
         text:   text(item, "text").unwrap_or_default(),
         emoji:  emoji(item),
         preset: text(item, "preset"),
         kind:   text(item, "status").and_then(|kind| Kind::read(&kind)),
      })
      .collect()
}

pub fn presets(raw: &str) -> Vec<Preset> {
   let list = Value::parse(raw).map(|list| list.items()).unwrap_or_default();
   list
      .iter()
      .filter_map(|item| {
         Some(Preset {
            id:    text(item, "id").unwrap_or_default(),
            name:  text(item, "name")?,
            emoji: emoji(item),
         })
      })
      .collect()
}

pub fn save_statuses(list: &[Status]) -> bool {
   settings::set("statuses", &settings::Value::Text(logic::statuses_json(list)))
}

pub fn save_presets(list: &[Preset]) -> bool {
   settings::set("presets", &settings::Value::Text(logic::presets_json(list)))
}

async fn row(query: &str, args: Vec<String>) -> Option<Vec<Cell>> {
   sql(query.to_owned(), args).await.ok()?.rows.into_iter().next()
}

/// The settings the client holds, so a new status leaves the rest of them alone.
pub async fn held() -> Vec<u8> {
   let row = row("SELECT hex(v) FROM user_settings_proto WHERE k = 'settings.preloaded'", Vec::new()).await;
   match row.as_ref().and_then(|row| row.first()) {
      Some(Cell::Text(hex)) => logic::unhex(hex),
      _ => Vec::new(),
   }
}

/// Your name and the address of your picture.
pub async fn me() -> (String, String) {
   let Some(user) = current_user() else {
      return ("User".to_owned(), logic::avatar(0, ""));
   };
   let row = row(
      "SELECT json_extract(CAST(v AS TEXT), '$.username'), json_extract(CAST(v AS TEXT), '$.avatar') FROM users WHERE k = ?",
      vec![format!("{user:020}")],
   )
   .await
   .unwrap_or_default();
   let cell = |at: usize| match row.get(at) {
      Some(Cell::Text(text)) => Some(text.clone()),
      _ => None,
   };
   (cell(0).unwrap_or_else(|| "User".to_owned()), logic::avatar(user, &cell(1).unwrap_or_default()))
}
