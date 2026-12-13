//! Words for what solo changed, and the Solo group's plain rules.

/// The toast after soloing someone, from how many others it muted.
#[must_use]
pub fn solo_note(muted: usize) -> String {
   match muted {
      0 => "Solo on. Nobody else needed muting".to_owned(),
      1 => "Solo on. Muted 1 other person for you".to_owned(),
      count => format!("Solo on. Muted {count} other people for you"),
   }
}

/// The toast after ending solo, from how many people it unmuted.
#[must_use]
pub fn stop_note(unmuted: usize) -> String {
   match unmuted {
      0 => "Solo off".to_owned(),
      1 => "Solo off. Unmuted 1 person".to_owned(),
      count => format!("Solo off. Unmuted {count} people"),
   }
}

/// The toast after soloing the group, from how many others it muted and how many of the group
/// are in the call.
#[must_use]
pub fn group_note(muted: usize, heard: usize) -> String {
   let heard = match heard {
      0 => "nobody from your Solo group is here yet".to_owned(),
      1 => "hearing 1 person from your Solo group".to_owned(),
      count => format!("hearing {count} people from your Solo group"),
   };
   match muted {
      0 => format!("Solo group on, {heard}. Nobody else needed muting"),
      1 => format!("Solo group on, {heard}. Muted 1 other person for you"),
      count => format!("Solo group on, {heard}. Muted {count} other people for you"),
   }
}

/// The people in the Solo group setting: ids separated by commas, spaces or new lines, each once,
/// in order. Anything that isn't an id is skipped.
#[must_use]
pub fn group(text: &str) -> Vec<u64> {
   let mut ids = Vec::new();
   for word in text.split(|c: char| c == ',' || c.is_whitespace()) {
      if let Ok(id) = word.trim().parse::<u64>()
         && id != 0
         && !ids.contains(&id)
      {
         ids.push(id);
      }
   }
   ids
}

/// The Solo group setting's text for `ids`.
#[must_use]
pub fn render(ids: &[u64]) -> String {
   ids.iter().map(u64::to_string).collect::<Vec<_>>().join(", ")
}

/// The setting's text with `id` added at the end, unless it is there already.
#[must_use]
pub fn with(text: &str, id: u64) -> String {
   let mut ids = group(text);
   if !ids.contains(&id) {
      ids.push(id);
   }
   render(&ids)
}

/// The setting's text without `id`.
#[must_use]
pub fn without(text: &str, id: u64) -> String {
   let ids = group(text).into_iter().filter(|&other| other != id).collect::<Vec<_>>();
   render(&ids)
}

/// Whether a group solo mutes `user` (unless they are muted by hand already): everyone in the
/// call but the account itself and the group.
#[must_use]
pub fn outsider(user: u64, me: Option<u64>, group: &[u64]) -> bool {
   Some(user) != me && !group.contains(&user)
}

/// Whether someone who just came into `channel` gets muted by the group solo running in `mine`.
#[must_use]
pub fn mutes_newcomer(user: u64, channel: Option<u64>, mine: Option<u64>, me: Option<u64>, group: &[u64], muted: &[u64]) -> bool {
   channel.is_some() && channel == mine && Some(user) != me && !group.contains(&user) && !muted.contains(&user)
}

/// Whether the account row button shows: switched on, and soloing, or in a call with a group.
#[must_use]
pub const fn button_shown(on: bool, soloing: bool, in_call: bool, group_size: usize) -> bool {
   on && (soloing || (in_call && group_size > 0))
}

/// A group solo kept between starts, as stored: a JSON list of id strings (storage takes only
/// JSON), its voice channel first, then the people it muted.
#[must_use]
pub fn encode(channel: u64, muted: &[u64]) -> String {
   let ids = std::iter::once(channel).chain(muted.iter().copied());
   format!("[{}]", ids.map(|id| format!("\"{id}\"")).collect::<Vec<_>>().join(","))
}

/// A group solo kept between starts, from storage: its voice channel and the people it muted.
#[must_use]
pub fn decode(text: &str) -> Option<(u64, Vec<u64>)> {
   let mut ids = group(&text.replace(['[', ']', '"'], " ")).into_iter();
   let channel = ids.next()?;
   Some((channel, ids.collect()))
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn counts_read_well() {
      assert_eq!(solo_note(0), "Solo on. Nobody else needed muting");
      assert_eq!(solo_note(1), "Solo on. Muted 1 other person for you");
      assert_eq!(solo_note(4), "Solo on. Muted 4 other people for you");
      assert_eq!(stop_note(0), "Solo off");
      assert_eq!(stop_note(2), "Solo off. Unmuted 2 people");
      assert_eq!(group_note(3, 2), "Solo group on, hearing 2 people from your Solo group. Muted 3 other people for you");
      assert_eq!(group_note(0, 1), "Solo group on, hearing 1 person from your Solo group. Nobody else needed muting");
      assert_eq!(group_note(1, 0), "Solo group on, nobody from your Solo group is here yet. Muted 1 other person for you");
   }

   #[test]
   fn the_group_reads_ids_once() {
      assert_eq!(group(""), Vec::<u64>::new());
      assert_eq!(group("11, 22,33\n44 22"), vec![11, 22, 33, 44]);
      assert_eq!(group("11, someone, 0, -5, 22"), vec![11, 22]);
      assert_eq!(render(&[11, 22]), "11, 22");
   }

   #[test]
   fn people_join_and_leave_the_group() {
      assert_eq!(with("", 11), "11");
      assert_eq!(with("11, 22", 33), "11, 22, 33");
      assert_eq!(with("11, 22", 22), "11, 22");
      assert_eq!(without("11, 22, 33", 22), "11, 33");
      assert_eq!(without("11", 11), "");
      assert_eq!(without("11", 99), "11");
   }

   #[test]
   fn a_group_solo_mutes_only_outsiders() {
      assert!(outsider(4, Some(1), &[2, 9]));
      assert!(!outsider(1, Some(1), &[2, 9]));
      assert!(!outsider(2, Some(1), &[2, 9]));
      assert!(outsider(1, None, &[]));
   }

   #[test]
   fn newcomers_to_the_call_are_muted_once() {
      let group = [2];
      assert!(mutes_newcomer(7, Some(100), Some(100), Some(1), &group, &[]));
      assert!(!mutes_newcomer(7, Some(100), Some(100), Some(1), &group, &[7]));
      assert!(!mutes_newcomer(2, Some(100), Some(100), Some(1), &group, &[]));
      assert!(!mutes_newcomer(1, Some(100), Some(100), Some(1), &group, &[]));
      assert!(!mutes_newcomer(7, Some(200), Some(100), Some(1), &group, &[]));
      assert!(!mutes_newcomer(7, None, None, Some(1), &group, &[]));
   }

   #[test]
   fn the_button_shows_in_calls_with_a_group_or_while_soloing() {
      assert!(button_shown(true, true, false, 0));
      assert!(button_shown(true, false, true, 3));
      assert!(!button_shown(true, false, true, 0));
      assert!(!button_shown(true, false, false, 3));
      assert!(!button_shown(false, true, true, 3));
   }

   #[test]
   fn the_muted_list_survives_storage() {
      assert_eq!(encode(100, &[5, 6, 7]), "[\"100\",\"5\",\"6\",\"7\"]");
      assert_eq!(encode(100, &[]), "[\"100\"]");
      assert_eq!(decode(&encode(100, &[5, 6, 7])), Some((100, vec![5, 6, 7])));
      assert_eq!(decode("[\"100\"]"), Some((100, vec![])));
      assert_eq!(decode("[]"), None);
      assert_eq!(decode(""), None);
   }
}
