//! Role mentions in a message, row labels and the command name.

/// The role ids mentioned as `<@&id>` in `content`, first seen first, without repeats.
pub fn role_mentions(content: &str) -> Vec<u64> {
   let mut found = Vec::new();
   for part in content.split("<@&").skip(1) {
      let Some((digits, _)) = part.split_once('>') else { continue };
      if let Ok(id) = digits.parse::<u64>()
         && !found.contains(&id)
      {
         found.push(id);
      }
   }
   found
}

/// How a member reads on the page: server nickname first, then display name, then username.
pub fn label(nick: Option<&str>, global: Option<&str>, username: Option<&str>, id: &str) -> String {
   let shown = nick.or(global).filter(|name| !name.is_empty());
   match (shown, username.filter(|user| !user.is_empty())) {
      (Some(shown), Some(user)) if shown != user => format!("{shown} (@{user})"),
      (_, Some(user)) => format!("@{user}"),
      (Some(shown), None) => shown.to_owned(),
      (None, None) => format!("Unknown member {id}"),
   }
}

/// The most ids Discord lists for a role.
pub const SERVER_MOST: usize = 100;

/// Whether `text` is a Discord id, so it can go into a query as it is.
pub fn is_id(text: &str) -> bool {
   (1..=20).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The note under the heading, from how many ids Discord listed, or none when it listed nothing.
pub const fn note(listed: Option<usize>) -> &'static str {
   match listed {
      Some(count) if count < SERVER_MOST => "Everyone with this role is listed.",
      Some(_) => {
         "Discord names at most 100 people, and the rest are members this client has loaded. \
          Scroll the member list to load more."
      },
      None => {
         "Only members this client has loaded are listed. In big servers, scroll the member list \
          to load more."
      },
   }
}

/// A command name Discord accepts: 1 to 32 of lowercase letters, digits, - and _.
pub fn command_name(raw: &str) -> Option<String> {
   let name = raw.trim().trim_start_matches('/').to_lowercase();
   let ok = (1..=32).contains(&name.chars().count())
      && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
   ok.then_some(name)
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn finds_role_mentions() {
      assert_eq!(role_mentions("hi <@&12> and <@&34> <@&12> <@56> <@&x>"), vec![12, 34]);
      assert!(role_mentions("no roles here").is_empty());
   }

   #[test]
   fn labels() {
      assert_eq!(label(Some("Nick"), Some("Glob"), Some("user"), "1"), "Nick (@user)");
      assert_eq!(label(None, Some("Glob"), Some("user"), "1"), "Glob (@user)");
      assert_eq!(label(None, None, Some("user"), "1"), "@user");
      assert_eq!(label(None, None, None, "1"), "Unknown member 1");
   }

   #[test]
   fn checks_ids() {
      assert!(is_id("123456789012345678"));
      assert!(!is_id(""));
      assert!(!is_id("12\"]"));
      assert!(!is_id("123456789012345678901"));
   }

   #[test]
   fn notes_say_how_complete_the_list_is() {
      assert!(note(Some(0)).starts_with("Everyone"));
      assert!(note(Some(99)).starts_with("Everyone"));
      assert!(note(Some(100)).starts_with("Discord names at most"));
      assert!(note(None).starts_with("Only members"));
   }

   #[test]
   fn command_names() {
      assert_eq!(command_name(" /InRole "), Some("inrole".to_owned()));
      assert_eq!(command_name("in role"), None);
   }
}
