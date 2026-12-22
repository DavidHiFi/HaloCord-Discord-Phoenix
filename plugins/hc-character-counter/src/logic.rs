//! How Character Counter counts the message box and words its label, with no
//! Sunbird calls, so it tests on the host.

/// How full the message is, which picks the counter's look.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tier {
   /// Under half the limit.
   Calm,
   /// From half the limit up to 90%.
   Near,
   /// 90% of the limit or more.
   Full,
}

/// Characters in `text`, counted as Discord counts them against the limit.
#[must_use]
pub fn count(text: &str) -> usize {
   text.chars().count()
}

/// Characters between the byte offsets `start` and `end` of `text`, or 0 when
/// they are not a range on char boundaries.
#[must_use]
pub fn selected(text: &str, start: u32, end: u32) -> usize {
   let (Ok(start), Ok(end)) = (usize::try_from(start), usize::try_from(end)) else {
      return 0;
   };
   text.get(start.min(end)..end.max(start)).map_or(0, count)
}

/// The counter's text: `340/2000`, or `12/340/2000` while 12 characters are selected.
#[must_use]
pub fn label(count: usize, selected: usize, max: usize) -> String {
   if selected > 0 {
      format!("{selected}/{count}/{max}")
   } else {
      format!("{count}/{max}")
   }
}

/// How full `count` of `max` is, on the original's 50% and 90% marks.
#[must_use]
pub fn tier(count: usize, max: usize) -> Tier {
   if max == 0 || count * 100 >= max * 90 {
      return if max == 0 { Tier::Calm } else { Tier::Full };
   }
   if count * 100 >= max * 50 {
      Tier::Near
   } else {
      Tier::Calm
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn counts_letters_not_bytes() {
      assert_eq!(count("héllo 👋"), 7);
      assert_eq!(count(""), 0);
   }

   #[test]
   fn selection_counts_the_chosen_range() {
      assert_eq!(selected("héllo", 0, 3), 2);
      assert_eq!(selected("héllo", 3, 0), 2);
      assert_eq!(selected("héllo", 2, 3), 0);
      assert_eq!(selected("abc", 1, 1), 0);
      assert_eq!(selected("abc", 1, 99), 0);
   }

   #[test]
   fn label_matches_the_original() {
      assert_eq!(label(340, 0, 2000), "340/2000");
      assert_eq!(label(340, 12, 2000), "12/340/2000");
   }

   #[test]
   fn tiers_follow_the_marks() {
      assert_eq!(tier(999, 2000), Tier::Calm);
      assert_eq!(tier(1000, 2000), Tier::Near);
      assert_eq!(tier(1799, 2000), Tier::Near);
      assert_eq!(tier(1800, 2000), Tier::Full);
      assert_eq!(tier(2001, 2000), Tier::Full);
      assert_eq!(tier(0, 0), Tier::Calm);
   }
}
