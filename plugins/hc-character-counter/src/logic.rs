//! How Character Counter counts the message box and words its label, with no
//! Sunbird calls, so it tests on the host.

/// How full the message is, which picks the counter's look.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tier {
   /// Well under the limit.
   Calm,
   /// Getting close to the limit.
   Near,
   /// At or over the danger mark, or past the limit.
   Full,
}

/// What the label shows.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
   /// Put the selected count in front, as `12/340/2000`, while text is selected.
   pub selected: bool,
   /// End with the limit, as `340/2000`.
   pub max:      bool,
   /// Count down to the limit, as `1660 left`, in place of counting up.
   pub left:     bool,
}

/// Characters in `text`, measured in UTF-16 code units like the original counter.
#[must_use]
pub fn count(text: &str) -> usize {
   text.encode_utf16().count()
}

/// UTF-16 code units between the byte offsets `start` and `end` of `text`, or 0 when
/// they are not a range on char boundaries.
#[must_use]
pub fn selected(text: &str, start: u32, end: u32) -> usize {
   let (Ok(start), Ok(end)) = (usize::try_from(start), usize::try_from(end)) else {
      return 0;
   };
   text.get(start.min(end)..end.max(start)).map_or(0, count)
}

/// The counter's text.
#[must_use]
pub fn label(count: usize, selected: usize, max: usize, shape: Shape) -> String {
   let mut label = String::new();
   if shape.selected && selected > 0 {
      label.push_str(&format!("{selected}/"));
   }
   if shape.left {
      let left = i64::try_from(max).unwrap_or(i64::MAX)
         - i64::try_from(count).unwrap_or(i64::MAX);
      label.push_str(&format!("{left} left"));
   } else {
      label.push_str(&count.to_string());
      if shape.max {
         label.push_str(&format!("/{max}"));
      }
   }
   label
}

/// How full `count` of `max` is, with `near` and `full` as percentages.
#[must_use]
pub fn tier(count: usize, max: usize, near: f64, full: f64) -> Tier {
   if count > max {
      return Tier::Full;
   }
   if max == 0 {
      return Tier::Calm;
   }
   #[allow(clippy::cast_precision_loss, reason = "message lengths are far below 2^52")]
   let percent = count as f64 * 100.0 / max as f64;
   if percent >= full {
      Tier::Full
   } else if percent >= near {
      Tier::Near
   } else {
      Tier::Calm
   }
}

/// Words in `text`, split on white space.
#[must_use]
pub fn words(text: &str) -> usize {
   text.split_whitespace().count()
}

#[cfg(test)]
mod tests {
   use super::*;

   const FULL: Shape = Shape {
      selected: true,
      max:      true,
      left:     false,
   };

   #[test]
   fn counts_as_javascript_string_length() {
      assert_eq!(count("héllo 👋"), 8);
      assert_eq!(count("e\u{301}"), 2);
      assert_eq!(count(""), 0);
   }

   #[test]
   fn selection_counts_the_chosen_range() {
      assert_eq!(selected("héllo", 0, 3), 2);
      assert_eq!(selected("héllo", 3, 0), 2);
      assert_eq!(selected("héllo", 2, 3), 0);
      assert_eq!(selected("abc", 1, 1), 0);
      assert_eq!(selected("abc", 1, 99), 0);
      assert_eq!(selected("a👋b", 1, 5), 2);
      assert_eq!(selected("a👋b", 5, 1), 2);
      assert_eq!(selected("a👋b", 2, 5), 0);
   }

   #[test]
   fn label_has_the_parts_asked_for() {
      assert_eq!(label(340, 0, 2000, FULL), "340/2000");
      assert_eq!(label(340, 12, 2000, FULL), "12/340/2000");
      assert_eq!(
         label(340, 12, 2000, Shape {
            selected: false,
            ..FULL
         }),
         "340/2000"
      );
      assert_eq!(
         label(340, 0, 2000, Shape {
            max: false,
            ..FULL
         }),
         "340"
      );
      assert_eq!(
         label(2010, 0, 2000, Shape {
            left: true,
            ..FULL
         }),
         "-10 left"
      );
   }

   #[test]
   fn emoji_draft_and_selection_use_the_same_units_as_the_limit() {
      let draft = "👋".repeat(1001);
      let used = count(&draft);
      let selected = selected(&draft, 0, 4);

      assert_eq!(label(used, selected, 2000, FULL), "2/2002/2000");
      assert_eq!(tier(used, 2000, 75.0, 90.0), Tier::Full);
   }

   #[test]
   fn tiers_follow_the_marks() {
      assert_eq!(tier(100, 2000, 75.0, 90.0), Tier::Calm);
      assert_eq!(tier(1500, 2000, 75.0, 90.0), Tier::Near);
      assert_eq!(tier(1800, 2000, 75.0, 90.0), Tier::Full);
      assert_eq!(tier(2001, 2000, 101.0, 101.0), Tier::Full);
      assert_eq!(tier(0, 0, 75.0, 90.0), Tier::Calm);
   }

   #[test]
   fn words_split_on_spaces() {
      assert_eq!(words("  one two\nthree "), 3);
      assert_eq!(words(""), 0);
   }
}
