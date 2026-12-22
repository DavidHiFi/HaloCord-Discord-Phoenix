//! Clickable Roles' plain parts: Discord's member list answer and the names shown for it.

/// How many people the list shows.
pub const SHOWN: usize = 25;
/// How long Discord's answer for a role is reused, in milliseconds.
pub const KEEP_MS: u64 = 60_000;

pub fn member_ids_path(guild: u64, role: u64) -> String {
    format!("/guilds/{guild}/roles/{role}/member-ids")
}

/// The ids in Discord's answer, a JSON list of id strings.
pub fn parse_ids(body: &str) -> Option<Vec<u64>> {
    let inner = body.trim().strip_prefix('[')?.strip_suffix(']')?;
    if inner.trim().is_empty() {
        return Some(Vec::new());
    }
    inner
        .split(',')
        .map(|part| part.trim().trim_matches('"').parse().ok())
        .collect()
}

/// The name to list someone by: server nickname, display name, username, else their id.
pub fn shown_name(
    id: u64,
    nick: Option<&str>,
    global: Option<&str>,
    username: Option<&str>,
) -> String {
    [nick, global, username]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .map_or_else(|| format!("User {id}"), str::to_owned)
}

/// The list's heading.
pub fn heading(role: &str, count: usize) -> String {
    let people = if count == 1 { "person" } else { "people" };
    format!("@{role}: {count} {people}")
}

/// The line under the heading.
pub fn note(count: usize) -> String {
    if count > SHOWN {
        format!("Showing the first {SHOWN}. Pick one to mention them.")
    } else {
        "Pick one to mention them.".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_answer() {
        assert_eq!(parse_ids(r#"["1", "22","333"]"#), Some(vec![1, 22, 333]));
        assert_eq!(parse_ids(" [] "), Some(vec![]));
        assert_eq!(parse_ids(r#"{"message":"Missing Access"}"#), None);
        assert_eq!(parse_ids(r#"["x"]"#), None);
    }

    #[test]
    fn names_people() {
        assert_eq!(shown_name(1, Some(" "), Some("Sam"), Some("sam")), "Sam");
        assert_eq!(shown_name(1, Some("Boss"), Some("Sam"), None), "Boss");
        assert_eq!(shown_name(9, None, None, None), "User 9");
    }

    #[test]
    fn words_the_list() {
        assert_eq!(heading("Mods", 1), "@Mods: 1 person");
        assert_eq!(heading("Mods", 30), "@Mods: 30 people");
        assert_eq!(note(30), "Showing the first 25. Pick one to mention them.");
        assert_eq!(note(3), "Pick one to mention them.");
    }
}
