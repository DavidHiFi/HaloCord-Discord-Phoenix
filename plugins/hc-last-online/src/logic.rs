//! When people were last online, kept free of host calls so it tests on the host.

use std::collections::HashMap;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
   /// Seen online since the plugin started watching.
   pub online:       bool,
   /// When they went offline, while they still are.
   pub last_offline: Option<u64>,
}

/// Folds one status into what we know. Returns whether anything changed.
pub fn update(map: &mut HashMap<u64, Seen>, user: u64, status: &str, now: u64) -> bool {
   let offline = status == "offline";
   match map.get_mut(&user) {
      Some(seen) if !offline => {
         let changed = !seen.online || seen.last_offline.is_some();
         *seen = Seen { online: true, last_offline: None };
         changed
      },
      Some(seen) => {
         if seen.online && seen.last_offline.is_none() {
            seen.last_offline = Some(now);
            true
         } else {
            false
         }
      },
      // First seen offline: when they left is unknown, so nothing is made up.
      None if offline => false,
      None => {
         map.insert(user, Seen { online: true, last_offline: None });
         true
      },
   }
}

/// Drops people offline longer than `max_age`. Returns whether any went.
pub fn prune(map: &mut HashMap<u64, Seen>, now: u64, max_age: u64) -> bool {
   let before = map.len();
   map.retain(|_, seen| seen.last_offline.is_none_or(|at| now.saturating_sub(at) <= max_age));
   map.len() != before
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
   Short,
   Ago,
   Long,
}

/// "3h", "3h ago" or "Last online 3h ago". Under a minute counts as a minute.
pub fn ago(diff: u64, style: Style) -> String {
   let amount = if diff >= DAY {
      format!("{}d", diff / DAY)
   } else if diff >= HOUR {
      format!("{}h", diff / HOUR)
   } else {
      format!("{}m", (diff / MINUTE).max(1))
   };
   match style {
      Style::Short => amount,
      Style::Ago => format!("{amount} ago"),
      Style::Long => format!("Last online {amount} ago"),
   }
}

/// Only the offline times are worth keeping across a restart.
pub fn encode(map: &HashMap<u64, Seen>) -> String {
   let mut pairs: Vec<(u64, u64)> = map.iter().filter_map(|(id, seen)| Some((*id, seen.last_offline?))).collect();
   pairs.sort_unstable();
   let body: Vec<String> = pairs.iter().map(|(id, at)| format!("\"{id}\":{at}")).collect();
   format!("{{{}}}", body.join(","))
}

pub fn decode(json: &str) -> HashMap<u64, Seen> {
   json.trim()
      .trim_start_matches('{')
      .trim_end_matches('}')
      .split(',')
      .filter_map(|pair| {
         let (id, at) = pair.split_once(':')?;
         let id = id.trim().trim_matches('"').parse().ok()?;
         let at = at.trim().parse().ok()?;
         Some((id, Seen { online: true, last_offline: Some(at) }))
      })
      .collect()
}

/// Adds the times in `json` (`{"id": ms}`, as HaloCord kept them) for people `map` doesn't have,
/// skipping times after `now` or older than `max_age`. Returns how many it added.
pub fn import(map: &mut HashMap<u64, Seen>, json: &str, now: u64, max_age: u64) -> usize {
   let mut added = 0;
   for (id, seen) in decode(json) {
      let Some(at) = seen.last_offline else { continue };
      if at > now || now - at > max_age || map.contains_key(&id) {
         continue;
      }
      map.insert(id, seen);
      added += 1;
   }
   added
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn tracks_going_offline() {
      let mut map = HashMap::new();
      assert!(!update(&mut map, 1, "offline", 10));
      assert!(map.is_empty());
      assert!(update(&mut map, 1, "online", 20));
      assert!(!update(&mut map, 1, "idle", 25));
      assert!(update(&mut map, 1, "offline", 30));
      assert_eq!(map[&1].last_offline, Some(30));
      assert!(!update(&mut map, 1, "offline", 40));
      assert_eq!(map[&1].last_offline, Some(30));
      assert!(update(&mut map, 1, "dnd", 50));
      assert_eq!(map[&1].last_offline, None);
   }

   #[test]
   fn words() {
      assert_eq!(ago(5_000, Style::Short), "1m");
      assert_eq!(ago(3 * HOUR + 5, Style::Ago), "3h ago");
      assert_eq!(ago(2 * DAY, Style::Long), "Last online 2d ago");
   }

   #[test]
   fn prunes_and_round_trips() {
      let mut map = HashMap::new();
      map.insert(1, Seen { online: true, last_offline: Some(100) });
      map.insert(2, Seen { online: true, last_offline: None });
      map.insert(175928847299117063, Seen { online: true, last_offline: Some(5 * DAY) });
      assert_eq!(encode(&map), format!("{{\"1\":100,\"175928847299117063\":{}}}", 5 * DAY));
      let back = decode(&encode(&map));
      assert_eq!(back.len(), 2);
      assert_eq!(back[&1].last_offline, Some(100));
      assert!(prune(&mut map, 7 * DAY, 3 * DAY));
      assert!(!map.contains_key(&1));
      assert!(map.contains_key(&2));
      assert!(decode("{}").is_empty());
   }

   #[test]
   fn imports_only_new_people() {
      let mut map = HashMap::new();
      map.insert(1, Seen { online: true, last_offline: None });
      map.insert(2, Seen { online: true, last_offline: Some(9 * DAY) });
      let pasted = format!("{{\"1\": {}, \"2\": {},\n \"3\": {}, \"4\": {}, \"5\": {}, \"x\": 1}}", 8 * DAY, 8 * DAY, 9 * DAY, DAY, 11 * DAY);
      assert_eq!(import(&mut map, &pasted, 10 * DAY, 7 * DAY), 1);
      assert_eq!(map[&1].last_offline, None);
      assert_eq!(map[&2].last_offline, Some(9 * DAY));
      assert_eq!(map[&3].last_offline, Some(9 * DAY));
      assert!(!map.contains_key(&4));
      assert!(!map.contains_key(&5));
      assert_eq!(import(&mut map, &pasted, 10 * DAY, 7 * DAY), 0);
      assert_eq!(import(&mut map, "", 10 * DAY, 7 * DAY), 0);
   }
}
