//! Which invite settings to send in place of the ones in Discord's request.

/// Seconds an invite lasts when Discord's dialog is left alone (7 days).
pub const CLIENT_AGE: i64 = 604_800;
/// Uses an invite allows when Discord's dialog is left alone (no limit).
pub const CLIENT_USES: i64 = 0;

/// The invite settings a request carries, each `None` when it leaves it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sent {
   pub age:       Option<i64>,
   pub uses:      Option<i64>,
   pub temporary: Option<bool>,
}

/// The invite settings to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
   pub age:       i64,
   pub uses:      i64,
   pub temporary: bool,
}

/// Whether a request still holds the dialog's own starting values, so the person did not pick any.
#[must_use]
pub fn untouched(sent: Sent) -> bool {
   sent.age.is_none_or(|age| age == CLIENT_AGE)
      && sent.uses.is_none_or(|uses| uses == CLIENT_USES)
      && !sent.temporary.unwrap_or(false)
}

/// The settings to write over the request's, or `None` to leave it as it is.
#[must_use]
pub fn rewrite(sent: Sent, wanted: Wanted, override_picks: bool) -> Option<Wanted> {
   if !override_picks && !untouched(sent) {
      return None;
   }
   let same = sent.age.unwrap_or(CLIENT_AGE) == wanted.age
      && sent.uses.unwrap_or(CLIENT_USES) == wanted.uses
      && sent.temporary.unwrap_or(false) == wanted.temporary;
   (!same).then_some(wanted)
}

/// A setting's text as seconds, falling back to `fallback` when it is not a whole number.
#[must_use]
pub fn number(text: &str, fallback: i64) -> i64 {
   text.trim().parse().unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
   use super::*;

   const FOREVER: Wanted = Wanted {
      age:       0,
      uses:      0,
      temporary: false,
   };

   fn sent(age: Option<i64>, uses: Option<i64>, temporary: Option<bool>) -> Sent {
      Sent {
         age,
         uses,
         temporary,
      }
   }

   #[test]
   fn dialog_defaults_are_untouched() {
      assert!(untouched(sent(Some(CLIENT_AGE), Some(0), Some(false))));
      assert!(untouched(sent(None, None, None)));
      assert!(!untouched(sent(Some(3600), Some(0), Some(false))));
      assert!(!untouched(sent(Some(CLIENT_AGE), Some(5), None)));
      assert!(!untouched(sent(None, None, Some(true))));
   }

   #[test]
   fn rewrites_untouched_requests() {
      let request = sent(Some(CLIENT_AGE), Some(0), Some(false));
      assert_eq!(rewrite(request, FOREVER, false), Some(FOREVER));
   }

   #[test]
   fn keeps_a_choice_the_person_made() {
      let request = sent(Some(3600), Some(10), Some(false));
      assert_eq!(rewrite(request, FOREVER, false), None);
      assert_eq!(rewrite(request, FOREVER, true), Some(FOREVER));
   }

   #[test]
   fn leaves_requests_that_already_match() {
      let wanted = Wanted {
         age:       CLIENT_AGE,
         uses:      0,
         temporary: false,
      };
      assert_eq!(rewrite(sent(None, None, None), wanted, false), None);
   }

   #[test]
   fn reads_numbers() {
      assert_eq!(number("3600", 0), 3600);
      assert_eq!(number(" 0 ", 5), 0);
      assert_eq!(number("soon", 5), 5);
   }
}
