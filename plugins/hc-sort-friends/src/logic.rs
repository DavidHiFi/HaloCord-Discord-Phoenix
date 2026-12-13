//! Sort Friends' logic: the order of friend requests, and how one reads on the page.

/// Discord's relationship type for a request someone sent you.
pub const INCOMING: u64 = 3;
/// Discord's relationship type for a request you sent.
pub const OUTGOING: u64 = 4;

/// One open friend request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
   pub display: Option<String>,
   pub name:    String,
   /// When it was sent, as Discord writes it, like `2026-12-01T10:20:30.123000+00:00`.
   pub since:   Option<String>,
   /// Discord filed it under spam.
   pub spam:    bool,
}

/// Newest first, and the ones without a date last. Discord's dates are all in the same form and
/// time zone, so their text sorts by time.
pub fn sort(requests: &mut [Request]) {
   requests.sort_by(|a, b| b.since.cmp(&a.since));
}

/// `since` as a day, like `1 Dec 2026`.
#[must_use]
pub fn day(since: &str) -> Option<String> {
   const MONTHS: [&str; 12] =
      ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
   let mut parts = since.get(..10)?.split('-');
   let year: u32 = parts.next()?.parse().ok()?;
   let month: usize = parts.next()?.parse().ok()?;
   let day: u32 = parts.next()?.parse().ok()?;
   Some(format!("{day} {} {year}", MONTHS.get(month.checked_sub(1)?)?))
}

/// The line for one request.
#[must_use]
pub fn line(request: &Request, dates: bool) -> String {
   let mut out = match request.display.as_deref().filter(|display| !display.is_empty()) {
      Some(display) if display != request.name => format!("{display} ({})", request.name),
      _ => request.name.clone(),
   };
   if let Some(day) = request.since.as_deref().filter(|_| dates).and_then(day) {
      out.push_str(", ");
      out.push_str(&day);
   }
   if request.spam {
      out.push_str(", marked as spam");
   }
   out
}

#[cfg(test)]
mod tests {
   use super::*;

   fn request(name: &str, since: Option<&str>) -> Request {
      Request {
         name: name.to_owned(),
         since: since.map(str::to_owned),
         ..Request::default()
      }
   }

   #[test]
   fn newest_first_and_undated_last() {
      let mut all = [
         request("old", Some("2025-01-31T10:00:00+00:00")),
         request("undated", None),
         request("new", Some("2026-12-01T10:00:00.5+00:00")),
         request("same second", Some("2026-12-01T10:00:00+00:00")),
      ];
      sort(&mut all);
      let names: Vec<_> = all.iter().map(|each| each.name.as_str()).collect();
      assert_eq!(names, ["new", "same second", "old", "undated"]);
   }

   #[test]
   fn writes_days() {
      assert_eq!(day("2026-12-01T10:00:00+00:00").as_deref(), Some("1 Dec 2026"));
      assert_eq!(day("2026-13-01T10:00:00+00:00"), None);
      assert_eq!(day("2026-00-01T10:00:00+00:00"), None);
      assert_eq!(day("soon"), None);
   }

   #[test]
   fn writes_lines() {
      let mut one = request("sam", Some("2026-12-01T10:00:00+00:00"));
      assert_eq!(line(&one, true), "sam, 1 Dec 2026");
      one.display = Some("Sam".to_owned());
      one.spam = true;
      assert_eq!(line(&one, true), "Sam (sam), 1 Dec 2026, marked as spam");
      assert_eq!(line(&one, false), "Sam (sam), marked as spam");
      one.display = Some(String::new());
      one.spam = false;
      assert_eq!(line(&one, false), "sam");
   }
}
