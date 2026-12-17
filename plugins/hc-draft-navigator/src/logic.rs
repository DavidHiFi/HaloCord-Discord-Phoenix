//! Plain parts of Draft Navigator: reading a cached draft row, filtering and the texts shown.

/// One unsent draft as Discord's cache holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
   pub channel: u64,
   pub text:    String,
   /// Milliseconds since 1970, 0 when the row has no time.
   pub at:      u64,
}

/// A draft with the names it is shown under.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
   pub draft:    Draft,
   pub guild:    Option<u64>,
   pub name:     String,
   pub location: String,
   /// False when the channel is not in the cache, so Jump is off.
   pub known:    bool,
}

const TEXT_FIELDS: [&str; 4] = ["content", "text", "draft", "message"];
const CHANNEL_FIELDS: [&str; 2] = ["channel_id", "channelId"];
const TIME_FIELDS: [&str; 4] = ["timestamp", "updated_at", "updatedAt", "last_updated"];

/// The last id-sized run of digits in a cache key such as `<account>:<channel>`, skipping short
/// parts like a draft kind.
pub fn key_id(key: &str) -> Option<u64> {
   key.rsplit(|c: char| !c.is_ascii_digit()).find(|part| part.len() >= 15)?.parse().ok().filter(|id| *id > 0)
}

/// Discord keeps thread-starter drafts beside message drafts; only message drafts are listed.
fn message_kind(kind: Option<String>) -> bool {
   kind.is_none_or(|kind| {
      let kind = kind.trim_matches('"').to_ascii_lowercase();
      kind.is_empty() || kind == "0" || kind == "channelmessage" || kind == "channel_message"
   })
}

/// Reads a draft from its cache key and its JSON value, already split into fields by the caller:
/// `text` is a plain JSON string value, `fields` the object's top-level members as raw text.
pub fn draft(key: &str, text: Option<&str>, fields: &[(String, String)]) -> Option<Draft> {
   let field = |names: &[&str]| fields.iter().find(|(name, value)| names.contains(&name.as_str()) && !value.is_empty()).map(|(_, value)| value.clone());
   if !message_kind(field(&["type", "draft_type", "draftType"])) {
      return None;
   }
   let body = text.map(str::to_owned).or_else(|| field(&TEXT_FIELDS))?;
   if body.trim().is_empty() {
      return None;
   }
   let channel = field(&CHANNEL_FIELDS).and_then(|id| id.trim_matches('"').parse().ok()).or_else(|| key_id(key))?;
   let at = field(&TIME_FIELDS).and_then(|time| time.parse::<f64>().ok()).map_or(0, millis);
   Some(Draft { channel, text: body, at })
}

/// Seconds or milliseconds to milliseconds.
fn millis(time: f64) -> u64 {
   if time <= 0.0 {
      0
   } else if time < 1e11 {
      (time * 1000.0) as u64
   } else {
      time as u64
   }
}

/// Newest first, then by channel id.
pub fn sort(list: &mut [Entry]) {
   list.sort_by(|a, b| b.draft.at.cmp(&a.draft.at).then(a.draft.channel.cmp(&b.draft.channel)));
}

/// Whether an entry matches the search, by channel name, place, draft text or channel id, case
/// ignored.
pub fn matches(entry: &Entry, query: &str) -> bool {
   let query = query.trim().to_lowercase();
   let id = entry.draft.channel.to_string();
   query.is_empty()
      || [&entry.name, &entry.location, &entry.draft.text, &id].iter().any(|field| field.to_lowercase().contains(&query))
}

/// The name and place of a channel that is not in the cache.
pub fn unknown(channel: u64) -> (String, String) {
   (format!("Unknown channel ({channel})"), "Channel unavailable".to_owned())
}

/// "3 drafts", or "1 of 3 drafts" while searching.
pub fn count(shown: usize, total: usize) -> String {
   let noun = if total == 1 { "draft" } else { "drafts" };
   if shown == total { format!("{total} {noun}") } else { format!("{shown} of {total} {noun}") }
}

/// The draft text cut to `limit` characters, with an ellipsis when cut.
pub fn preview(text: &str, limit: usize) -> String {
   let text = text.trim();
   if text.chars().count() <= limit {
      return text.to_owned();
   }
   let cut: String = text.chars().take(limit).collect();
   format!("{}…", cut.trim_end())
}

/// "Server / Category", or just the server when the channel has no category.
pub fn place(server: &str, category: Option<&str>) -> String {
   match category.filter(|name| !name.is_empty()) {
      Some(category) => format!("{server} / {category}"),
      None => server.to_owned(),
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   fn f(name: &str, value: &str) -> (String, String) {
      (name.to_owned(), value.to_owned())
   }

   #[test]
   fn key_takes_last_id() {
      assert_eq!(key_id("00000000000000000001:01234567890123456789"), Some(1_234_567_890_123_456_789));
      assert_eq!(key_id("1234567890123456789:0"), Some(1_234_567_890_123_456_789));
      assert_eq!(key_id("42"), None);
      assert_eq!(key_id("drafts"), None);
   }

   #[test]
   fn reads_object_and_string_rows() {
      const ID: &str = "1:111111111111111111";
      let got = draft(ID, None, &[f("content", "hello"), f("timestamp", "1700000000")]).unwrap();
      assert_eq!(got, Draft { channel: 111_111_111_111_111_111, text: "hello".into(), at: 1_700_000_000_000 });
      let got = draft("x", None, &[f("channel_id", "\"9\""), f("text", "yo")]).unwrap();
      assert_eq!(got.channel, 9);
      assert_eq!(draft(ID, Some("plain"), &[]).unwrap().text, "plain");
      assert_eq!(draft(ID, None, &[f("content", "  ")]), None);
      assert_eq!(draft(ID, None, &[f("content", "hi"), f("type", "1")]), None);
      assert!(draft(ID, None, &[f("content", "hi"), f("type", "0")]).is_some());
      assert!(draft("42", Some("no channel"), &[]).is_none());
   }

   #[test]
   fn search_and_texts() {
      let entry = Entry {
         draft:    Draft { channel: 1, text: "Pizza tonight?".into(), at: 0 },
         guild:    Some(2),
         name:     "#general".into(),
         location: "Friends / Chat".into(),
         known:    true,
      };
      assert!(matches(&entry, "pizza"));
      assert!(matches(&entry, "friends"));
      assert!(!matches(&entry, "tacos"));
      assert_eq!(unknown(5).1, "Channel unavailable");
      assert_eq!(count(3, 3), "3 drafts");
      assert_eq!(count(1, 3), "1 of 3 drafts");
      assert_eq!(count(1, 1), "1 draft");
      assert_eq!(preview("abcdef", 3), "abc…");
      assert_eq!(place("Friends", Some("Chat")), "Friends / Chat");
      assert_eq!(place("Friends", None), "Friends");
   }
}
