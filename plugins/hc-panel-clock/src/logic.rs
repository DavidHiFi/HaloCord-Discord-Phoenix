//! What the clock panel says, and how long until it has to say something else.

use hcs_logic::time::{
   Civil,
   MONTHS,
   WEEKDAYS,
   clock,
};

/// "3:45:10 PM", "3:45 PM", "15:45:10" or "15:45".
#[must_use]
pub fn time_line(time: &Civil, h24: bool, seconds: bool) -> String {
   let short = clock(time, h24);
   if !seconds {
      return short;
   }
   match short.split_once(' ') {
      Some((digits, half)) => format!("{digits}:{:02} {half}", time.second),
      None => format!("{short}:{:02}", time.second),
   }
}

/// "Fri, Dec 18".
#[must_use]
pub fn date_line(time: &Civil) -> String {
   format!(
      "{}, {} {}",
      &WEEKDAYS[time.weekday][..3],
      &MONTHS[time.month as usize - 1][..3],
      time.day
   )
}

/// Milliseconds until the shown text changes: the next second, or the next minute.
#[must_use]
pub fn wait_ms(now_ms: u64, seconds: bool) -> u32 {
   let step = if seconds { 1_000 } else { 60_000 };
   (step - now_ms % step) as u32
}

#[cfg(test)]
mod tests {
   use hcs_logic::time::civil;

   use super::*;

   const DEC_11_10AM: i64 = 1_796_983_200_000;

   #[test]
   fn the_four_clock_faces() {
      let afternoon = civil(DEC_11_10AM + (5 * 3600 + 45 * 60 + 7) * 1000, 0);
      assert_eq!(time_line(&afternoon, false, true), "3:45:07 PM");
      assert_eq!(time_line(&afternoon, false, false), "3:45 PM");
      assert_eq!(time_line(&afternoon, true, true), "15:45:07");
      assert_eq!(time_line(&afternoon, true, false), "15:45");
   }

   #[test]
   fn the_date_is_short() {
      assert_eq!(date_line(&civil(DEC_11_10AM, 0)), "Fri, Dec 11");
   }

   #[test]
   fn waits_for_the_next_change() {
      assert_eq!(wait_ms(1_250, true), 750);
      assert_eq!(wait_ms(2_000, true), 1_000);
      assert_eq!(wait_ms(61_000, false), 59_000);
   }
}
