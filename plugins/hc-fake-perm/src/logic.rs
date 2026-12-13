//! What is hidden, as small keys that outlive a restart.

/// A hidden thing: a message in a channel, or a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hidden {
   Message { channel: u64, message: u64 },
   User(u64),
}

impl Hidden {
   /// The key saved in storage, like `m:123:456` or `u:789`.
   #[must_use]
   pub fn key(self) -> String {
      match self {
         Self::Message { channel, message } => format!("m:{channel}:{message}"),
         Self::User(user) => format!("u:{user}"),
      }
   }

   /// Reads a saved key back.
   #[must_use]
   pub fn parse(key: &str) -> Option<Self> {
      let mut parts = key.split(':');
      match (parts.next()?, parts.next()?) {
         ("m", channel) => Some(Self::Message { channel: channel.parse().ok()?, message: parts.next()?.parse().ok()? }),
         ("u", user) => Some(Self::User(user.parse().ok()?)),
         _ => None,
      }
   }
}

/// Adds `key` to `keys`, keeping the newest `most` and returning the one dropped.
pub fn keep(keys: &mut Vec<String>, key: String, most: usize) -> Option<String> {
   if keys.contains(&key) {
      return None;
   }
   keys.push(key);
   if keys.len() > most.max(1) { Some(keys.remove(0)) } else { None }
}

#[cfg(test)]
mod tests {
   use super::*;

    #[test]
    fn keys_round_trip() {
        for hidden in [Hidden::Message { channel: 1, message: 2 }, Hidden::User(3)] {
            assert_eq!(Hidden::parse(&hidden.key()), Some(hidden));
        }
    }

    #[test]
    fn bad_keys_are_refused() {
        for key in ["", "m:1", "m:x:2", "u:", "z:1", "u:x"] {
            assert_eq!(Hidden::parse(key), None, "{key}");
        }
    }

    #[test]
    fn the_newest_are_kept() {
        let mut keys = Vec::new();
        assert_eq!(keep(&mut keys, "u:1".to_owned(), 2), None);
        assert_eq!(keep(&mut keys, "u:2".to_owned(), 2), None);
        assert_eq!(keep(&mut keys, "u:2".to_owned(), 2), None);
        assert_eq!(keep(&mut keys, "u:3".to_owned(), 2), Some("u:1".to_owned()));
        assert_eq!(keys, ["u:2", "u:3"]);
    }

    #[test]
    fn a_zero_cap_still_keeps_one() {
        let mut keys = Vec::new();
        assert_eq!(keep(&mut keys, "u:1".to_owned(), 0), None);
        assert_eq!(keep(&mut keys, "u:2".to_owned(), 0), Some("u:1".to_owned()));
    }
}
