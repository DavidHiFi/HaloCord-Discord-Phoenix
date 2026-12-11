//! Reading stream events and wording the panel that lists a stream's viewers.

/// The person streaming, from a `stream_key` such as `guild:1:2:3` or `call:2:3`.
#[must_use]
pub fn streamer(key: &str) -> Option<u64> {
   let mut parts = key.split(':');
   let kind = parts.next()?;
   let wanted = match kind {
      "guild" => 3,
      "call" => 2,
      _ => return None,
   };
   let rest: Vec<&str> = parts.collect();
   if rest.len() != wanted {
      return None;
   }
   rest.last()?.parse().ok()
}

/// The panel's title for `count` viewers.
#[must_use]
pub fn title(count: usize) -> String {
   match count {
      0 => "No one is watching yet".to_owned(),
      1 => "1 person is watching".to_owned(),
      count => format!("{count} people are watching"),
   }
}

/// Up to `shown` names joined with commas, then how many more there are.
#[must_use]
pub fn names(names: &[String], shown: usize) -> String {
   if names.is_empty() {
      return String::new();
   }
   let shown = shown.max(1).min(names.len());
   let mut out = names[..shown].join(", ");
   let rest = names.len() - shown;
   if rest > 0 {
      out.push_str(&format!(" and {rest} more"));
   }
   out
}

/// The people in `now` who were not in `before`, then those in `before` who left.
#[must_use]
pub fn changes(before: &[u64], now: &[u64]) -> (Vec<u64>, Vec<u64>) {
   let joined = now.iter().copied().filter(|id| !before.contains(id)).collect();
   let left = before.iter().copied().filter(|id| !now.contains(id)).collect();
   (joined, left)
}

/// A name to show: the display name, else the username, else a stand-in.
#[must_use]
pub fn shown_name(global: Option<&str>, username: Option<&str>) -> String {
   global
      .filter(|name| !name.trim().is_empty())
      .or(username.filter(|name| !name.trim().is_empty()))
      .unwrap_or("Someone")
      .to_owned()
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn reads_stream_keys() {
      assert_eq!(streamer("guild:10:20:30"), Some(30));
      assert_eq!(streamer("call:20:30"), Some(30));
      assert_eq!(streamer("guild:10:20"), None);
      assert_eq!(streamer("call:20:30:40"), None);
      assert_eq!(streamer("other:1"), None);
      assert_eq!(streamer("call:20:me"), None);
   }

   #[test]
   fn words_titles() {
      assert_eq!(title(0), "No one is watching yet");
      assert_eq!(title(1), "1 person is watching");
      assert_eq!(title(4), "4 people are watching");
   }

   #[test]
   fn joins_names() {
      let list = ["Ana", "Bo", "Cy"].map(str::to_owned);
      assert_eq!(names(&list, 5), "Ana, Bo, Cy");
      assert_eq!(names(&list, 2), "Ana, Bo and 1 more");
      assert_eq!(names(&list, 0), "Ana and 2 more");
      assert_eq!(names(&[], 3), "");
   }

   #[test]
   fn finds_changes() {
      assert_eq!(changes(&[1, 2], &[2, 3]), (vec![3], vec![1]));
      assert_eq!(changes(&[], &[]), (vec![], vec![]));
   }

   #[test]
   fn picks_names() {
      assert_eq!(shown_name(Some("Ana"), Some("ana1")), "Ana");
      assert_eq!(shown_name(Some(" "), Some("ana1")), "ana1");
      assert_eq!(shown_name(None, None), "Someone");
   }
}
