//! When a reaction on your message is worth a banner, and how it reads, with
//! no Sunbird calls, so it tests on the host.

use std::collections::HashMap;

/// What one `MESSAGE_REACTION_ADD` says, already read from the payload.
pub struct Reaction {
   pub me:      u64,
   pub user:    u64,
   pub author:  Option<u64>,
   pub guild:   Option<u64>,
   pub message: u64,
   pub bot:     bool,
   pub at:      u64,
}

pub struct Rules {
   pub in_dms:      bool,
   pub in_servers:  bool,
   pub ignore_bots: bool,
   pub ignore_self: bool,
   /// Milliseconds to stay quiet about the same message after a banner.
   pub quiet:       u64,
}

/// Last banner time per message, so a pile of reactions makes one banner.
#[derive(Default)]
pub struct Recent(HashMap<u64, u64>);

impl Recent {
   /// Whether `reaction` gets a banner, and notes it when it does.
   pub fn admit(&mut self, reaction: &Reaction, rules: &Rules) -> bool {
      if reaction.author != Some(reaction.me) {
         return false;
      }
      if rules.ignore_self && reaction.user == reaction.me {
         return false;
      }
      if reaction.bot && rules.ignore_bots {
         return false;
      }
      let allowed = if reaction.guild.is_some() { rules.in_servers } else { rules.in_dms };
      if !allowed {
         return false;
      }
      if let Some(last) = self.0.get(&reaction.message)
         && reaction.at.saturating_sub(*last) < rules.quiet
      {
         return false;
      }
      if self.0.len() > 512 {
         let cutoff = reaction.at.saturating_sub(rules.quiet);
         self.0.retain(|_, at| *at >= cutoff);
      }
      self.0.insert(reaction.message, reaction.at);
      true
   }
}

/// The emoji as text: the character itself, or `:name:` for a custom one.
#[must_use]
pub fn emoji(name: Option<&str>, custom: bool) -> String {
   match (name, custom) {
      (Some(name), true) => format!(":{name}:"),
      (Some(name), false) => name.to_owned(),
      (None, _) => "a reaction".to_owned(),
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   const RULES: Rules = Rules {
      in_dms:      true,
      in_servers:  true,
      ignore_bots: true,
      ignore_self: true,
      quiet:       10_000,
   };

   fn on(user: u64, guild: Option<u64>, message: u64, at: u64) -> Reaction {
      Reaction {
         me: 1,
         user,
         author: Some(1),
         guild,
         message,
         bot: false,
         at,
      }
   }

   #[test]
   fn only_others_on_mine() {
      let mut recent = Recent::default();
      assert!(!recent.admit(&on(1, None, 5, 0), &RULES));
      let mut theirs = on(2, None, 6, 0);
      theirs.author = Some(3);
      assert!(!recent.admit(&theirs, &RULES));
      assert!(recent.admit(&on(2, None, 7, 0), &RULES));
      let log_self = Rules { ignore_self: false, ..RULES };
      assert!(recent.admit(&on(1, None, 9, 0), &log_self));
      let mut bot = on(2, None, 8, 0);
      bot.bot = true;
      assert!(!recent.admit(&bot, &RULES));
   }

   #[test]
   fn quiet_window_and_places() {
      let mut recent = Recent::default();
      assert!(recent.admit(&on(2, Some(9), 5, 0), &RULES));
      assert!(!recent.admit(&on(3, Some(9), 5, 9_999), &RULES));
      assert!(recent.admit(&on(3, Some(9), 5, 10_000), &RULES));
      let no_servers = Rules { in_servers: false, ..RULES };
      assert!(!recent.admit(&on(2, Some(9), 6, 0), &no_servers));
      assert!(recent.admit(&on(2, None, 6, 0), &no_servers));
   }

   #[test]
   fn emoji_text() {
      assert_eq!(emoji(Some("👍"), false), "👍");
      assert_eq!(emoji(Some("pog"), true), ":pog:");
      assert_eq!(emoji(None, false), "a reaction");
   }
}
