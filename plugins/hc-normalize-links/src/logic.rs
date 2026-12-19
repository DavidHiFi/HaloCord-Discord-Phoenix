//! Discord link cleanup, with no Sunbird calls, so it tests on the host.

const HOSTS: [&str; 6] = [
   "canary.discord.com",
   "ptb.discord.com",
   "canary.discordapp.com",
   "ptb.discordapp.com",
   "discordapp.com",
   "www.discord.com",
];

/// What to rewrite.
#[derive(Clone, Copy)]
pub struct Rules {
   /// Only `/channels/` message links, or every link to those hosts.
   pub only_messages: bool,
   /// Also turn `discordapp.com` into `discord.com`.
   pub old_domain:    bool,
}

/// `text` with every matching Discord link pointed at `discord.com`.
#[must_use]
pub fn normalize(text: &str, rules: Rules) -> String {
   let mut out = String::with_capacity(text.len());
   let mut rest = text;
   while let Some(at) = rest.find("https://") {
      let (before, link) = rest.split_at(at);
      out.push_str(before);
      let after = &link["https://".len()..];
      match HOSTS
         .iter()
         .find(|host| matches(after, host, rules))
      {
         Some(host) => {
            out.push_str("https://discord.com");
            rest = &after[host.len()..];
         },
         None => {
            out.push_str("https://");
            rest = after;
         },
      }
   }
   out.push_str(rest);
   out
}

fn matches(after: &str, host: &str, rules: Rules) -> bool {
   let Some(path) = after.strip_prefix(host) else {
      return false;
   };
   if !path.is_empty() && !path.starts_with('/') {
      return false;
   }
   if host.ends_with("discordapp.com") && !rules.old_domain {
      return false;
   }
   !rules.only_messages || path.starts_with("/channels/")
}

/// Create the stable Discord link for a guild message or direct message.
#[must_use]
pub fn message_link(guild: Option<u64>, channel: u64, message: u64) -> String {
   let guild = guild.map_or_else(|| "@me".to_owned(), |id| id.to_string());
   format!("https://discord.com/channels/{guild}/{channel}/{message}")
}

#[cfg(test)]
mod tests {
   use super::*;

   const MESSAGES: Rules = Rules {
      only_messages: true,
      old_domain:    true,
   };
   const ALL: Rules = Rules {
      only_messages: false,
      old_domain:    false,
   };

   #[test]
   fn copies_stable_links_for_guilds_and_direct_messages() {
      assert_eq!(message_link(Some(1), 2, 3), "https://discord.com/channels/1/2/3");
      assert_eq!(message_link(None, 2, 3), "https://discord.com/channels/@me/2/3");
   }

   #[test]
   fn message_links() {
      assert_eq!(
         normalize("see https://canary.discord.com/channels/1/2/3 and https://ptb.discord.com/channels/@me/4", MESSAGES),
         "see https://discord.com/channels/1/2/3 and https://discord.com/channels/@me/4"
      );
      assert_eq!(
         normalize("https://discordapp.com/channels/1/2/3", MESSAGES),
         "https://discord.com/channels/1/2/3"
      );
   }

   #[test]
   fn leaves_others() {
      let text = "https://canary.discord.com/download https://example.com/canary.discord.com/channels/1 https://canary.discord.community/channels/1";
      assert_eq!(normalize(text, MESSAGES), text);
      assert_eq!(normalize("no links here", MESSAGES), "no links here");
   }

   #[test]
   fn every_link_when_asked() {
      for url in ["https://ptb.discordapp.com/channels/1", "https://canary.discordapp.com/channels/2"] {
         assert_eq!(normalize(url, ALL), url);
      }
      assert_eq!(
         normalize("https://ptb.discord.com/download", ALL),
         "https://discord.com/download"
      );
      assert_eq!(
         normalize("https://discordapp.com/channels/1/2", ALL),
         "https://discordapp.com/channels/1/2"
      );
   }
}
