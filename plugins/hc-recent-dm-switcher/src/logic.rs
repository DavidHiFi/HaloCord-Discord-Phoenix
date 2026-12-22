//! Pure parts of Recent DM Switcher: the key setting, the DM order and stepping through it.

/// A key and the modifiers held with it, as the settings spell them, like `Ctrl+Shift+Tab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys {
   pub key:   String,
   pub ctrl:  bool,
   pub shift: bool,
   pub alt:   bool,
}

/// Reads `Ctrl+Tab` style text. Discord only passes a shortcut on with Ctrl or Alt held.
#[must_use]
pub fn parse_keys(text: &str) -> Option<Keys> {
   let mut keys = Keys {
      key:   String::new(),
      ctrl:  false,
      shift: false,
      alt:   false,
   };
   for part in text.split('+').map(str::trim).filter(|part| !part.is_empty()) {
      match part.to_ascii_lowercase().as_str() {
         "ctrl" | "control" | "cmd" | "command" => keys.ctrl = true,
         "shift" => keys.shift = true,
         "alt" | "option" => keys.alt = true,
         key if keys.key.is_empty() => keys.key = key.to_owned(),
         _ => return None,
      }
   }
   (!keys.key.is_empty() && (keys.ctrl || keys.alt)).then_some(keys)
}

/// A DM or group DM from the cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dm {
   pub id:   u64,
   pub name: String,
   /// The newest message's id, which grows with time, or 0 for none.
   pub last: u64,
}

/// How the list is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
   /// DMs you opened through the switcher or chatted in lately first, then the rest by newest message.
   Visited,
   /// Newest message first, like Discord's own DM list.
   Messages,
}

/// The DMs to step through, at most `most` of them. `visited` holds channel ids, newest first.
#[must_use]
pub fn ordered(mut dms: Vec<Dm>, visited: &[u64], order: Order, most: usize) -> Vec<Dm> {
   dms.sort_by(|a, b| b.last.cmp(&a.last).then(a.id.cmp(&b.id)));
   dms.dedup_by_key(|dm| dm.id);
   if order == Order::Visited {
      let rank = |id: u64| visited.iter().position(|seen| *seen == id).unwrap_or(usize::MAX);
      dms.sort_by_key(|dm| rank(dm.id));
   }
   dms.truncate(most);
   dms
}

/// Puts `id` at the front of the visit list, keeping at most `most`.
pub fn visit(visited: &mut Vec<u64>, id: u64, most: usize) {
   visited.retain(|seen| *seen != id);
   visited.insert(0, id);
   visited.truncate(most);
}

/// The next place in a list of `len` DMs from `at`, where `at` is none when the open channel is
/// not in the list. Forward from nowhere lands on the first; back from nowhere on the last.
#[must_use]
pub fn step(len: usize, at: Option<usize>, forward: bool) -> Option<usize> {
   if len == 0 {
      return None;
   }
   Some(match (at, forward) {
      (None, true) => 0,
      (None, false) => len - 1,
      (Some(at), true) => (at + 1) % len,
      (Some(at), false) => (at + len - 1) % len,
   })
}

/// The settings, clamped to what makes sense.
#[must_use]
pub fn clamp_most(value: f64) -> usize {
   whole(value, 2, 100, 20)
}

#[must_use]
pub fn clamp_streak(value: f64) -> u64 {
   whole(value, 200, 10_000, 1500) as u64
}

fn whole(value: f64, low: usize, high: usize, fallback: usize) -> usize {
   if !value.is_finite() {
      return fallback;
   }
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped first")]
   let value = value.round().clamp(low as f64, high as f64) as usize;
   value
}

/// The toast while stepping, like `2/5 · Name`.
#[must_use]
pub fn label(at: usize, len: usize, name: &str) -> String {
   format!("{}/{len} · {name}", at + 1)
}

/// A group DM's name: its own, else its people's names joined, else a stand-in.
#[must_use]
pub fn group_name(own: Option<&str>, people: &[String]) -> String {
   match own.map(str::trim).filter(|own| !own.is_empty()) {
      Some(own) => own.to_owned(),
      None if !people.is_empty() => people.join(", "),
      None => "Group DM".to_owned(),
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   fn dm(id: u64, last: u64) -> Dm {
      Dm {
         id,
         name: format!("dm{id}"),
         last,
      }
   }

   #[test]
   fn keys_parse() {
      let keys = parse_keys("Ctrl + Shift + Tab").unwrap();
      assert_eq!((keys.key.as_str(), keys.ctrl, keys.shift, keys.alt), ("tab", true, true, false));
      assert!(parse_keys("Tab").is_none());
      assert!(parse_keys("Ctrl+A+B").is_none());
      assert!(parse_keys("").is_none());
      assert_eq!(parse_keys("alt+q").unwrap().key, "q");
   }

   #[test]
   fn newest_message_first() {
      let list = ordered(vec![dm(1, 10), dm(2, 30), dm(3, 20), dm(2, 30)], &[], Order::Messages, 20);
      assert_eq!(list.iter().map(|dm| dm.id).collect::<Vec<_>>(), [2, 3, 1]);
   }

   #[test]
   fn visited_first_then_messages() {
      let list = ordered(vec![dm(1, 10), dm(2, 30), dm(3, 20), dm(4, 5)], &[4, 1], Order::Visited, 3);
      assert_eq!(list.iter().map(|dm| dm.id).collect::<Vec<_>>(), [4, 1, 2]);
   }

   #[test]
   fn visits_move_to_front() {
      let mut seen = vec![1, 2, 3];
      visit(&mut seen, 3, 3);
      assert_eq!(seen, [3, 1, 2]);
      visit(&mut seen, 9, 3);
      assert_eq!(seen, [9, 3, 1]);
   }

   #[test]
   fn stepping_wraps() {
      assert_eq!(step(0, None, true), None);
      assert_eq!(step(3, None, true), Some(0));
      assert_eq!(step(3, None, false), Some(2));
      assert_eq!(step(3, Some(2), true), Some(0));
      assert_eq!(step(3, Some(0), false), Some(2));
      assert_eq!(step(1, Some(0), true), Some(0));
   }

   #[test]
   fn settings_clamp() {
      assert_eq!(clamp_most(f64::NAN), 20);
      assert_eq!(clamp_most(0.0), 2);
      assert_eq!(clamp_most(500.0), 100);
      assert_eq!(clamp_streak(50.0), 200);
      assert_eq!(clamp_streak(f64::INFINITY), 1500);
      assert_eq!(clamp_streak(2400.4), 2400);
   }

   #[test]
   fn names() {
      assert_eq!(label(1, 5, "Sam"), "2/5 · Sam");
      assert_eq!(group_name(Some("  "), &["A".into(), "B".into()]), "A, B");
      assert_eq!(group_name(Some("Crew"), &[]), "Crew");
      assert_eq!(group_name(None, &[]), "Group DM");
   }
}
