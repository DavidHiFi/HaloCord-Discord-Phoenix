//! When an account was made, from its id, with no Sunbird calls, so it tests
//! on the host.

/// Discord's epoch, the first second of 2015, in milliseconds.
const DISCORD_EPOCH: u64 = 1_420_070_400_000;

const MONTHS: [&str; 12] = [
   "January", "February", "March", "April", "May", "June", "July", "August", "September",
   "October", "November", "December",
];

const DAYS: [&str; 7] = [
   "Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday",
];

/// When `id` was made, in milliseconds since the Unix epoch.
#[must_use]
pub const fn created(id: u64) -> u64 {
   (id >> 22) + DISCORD_EPOCH
}

/// Whole elapsed days from `then` to `now`, both in local milliseconds,
/// never below zero.
#[must_use]
pub fn days_between(then: i64, now: i64) -> i64 {
   (now - then).max(0) / 86_400_000
}

/// "Today", "Yesterday" or "N days ago".
#[must_use]
pub fn ago(days: i64) -> String {
   match days {
      0 => "Today".to_owned(),
      1 => "Yesterday".to_owned(),
      _ => format!("{days} days ago"),
   }
}

/// The year, month (1 to 12) and day of `days` since the epoch.
#[must_use]
pub fn civil(days: i64) -> (i64, usize, i64) {
   let days = days + 719_468;
   let era = days.div_euclid(146_097);
   let doe = days - era * 146_097;
   let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
   let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
   let mp = (5 * doy + 2) / 153;
   let day = doy - (153 * mp + 2) / 5 + 1;
   let month = if mp < 10 { mp + 3 } else { mp - 9 };
   let year = yoe + era * 400 + i64::from(month <= 2);
   (year, usize::try_from(month).unwrap_or(1), day)
}

/// How the time of day is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
   pub hours24: bool,
   pub seconds: bool,
   pub weekday: bool,
}

/// `local` (milliseconds, already shifted to the local zone) as
/// "Saturday 3 March 2018, 4:05:09 pm".
#[must_use]
pub fn stamp(local: i64, clock: Clock) -> String {
   let days = local.div_euclid(86_400_000);
   let secs = local.rem_euclid(86_400_000) / 1000;
   let (year, month, day) = civil(days);
   let (hour, minute, second) = (secs / 3600, secs / 60 % 60, secs % 60);
   let weekday = if clock.weekday {
      let at = usize::try_from(days.rem_euclid(7)).unwrap_or(0);
      format!("{} ", DAYS[at])
   } else {
      String::new()
   };
   let seconds = if clock.seconds { format!(":{second:02}") } else { String::new() };
   let time = if clock.hours24 {
      format!("{hour:02}:{minute:02}{seconds}")
   } else {
      let half = if hour < 12 { "am" } else { "pm" };
      let shown = match hour % 12 {
         0 => 12,
         other => other,
      };
      format!("{shown}:{minute:02}{seconds} {half}")
   };
   format!("{weekday}{day} {} {year}, {time}", MONTHS[month - 1])
}

/// The full line: "Account created: <stamp> (<ago>)".
#[must_use]
pub fn line(id: u64, now: u64, offset_secs: i64, clock: Clock) -> String {
   let shift = offset_secs * 1000;
   let then = i64::try_from(created(id)).unwrap_or(0) + shift;
   let now = i64::try_from(now).unwrap_or(0) + shift;
   format!("Account created: {} ({})", stamp(then, clock), ago(days_between(then, now)))
}

#[cfg(test)]
mod tests {
   use super::*;

   const PLAIN: Clock = Clock {
      hours24: false,
      seconds: true,
      weekday: false,
   };

   #[test]
   fn reads_the_time_from_an_id() {
      // Discord's documented example snowflake, made 2016-04-30 11:18:25.796 UTC.
      assert_eq!(created(175_928_847_299_117_063), 1_462_015_105_796);
   }

   #[test]
   fn counts_elapsed_days() {
      let day = 86_400_000;
      assert_eq!(days_between(10 * day + 5, 10 * day + 9), 0);
      assert_eq!(days_between(10 * day + day - 1, 11 * day), 0);
      assert_eq!(days_between(10 * day + day - 1, 12 * day), 1);
      assert_eq!(days_between(11 * day, 10 * day), 0);
      assert_eq!(ago(0), "Today");
      assert_eq!(ago(1), "Yesterday");
      assert_eq!(ago(42), "42 days ago");
   }

   #[test]
   fn writes_dates_and_times() {
      let at = 1_462_015_105_796;
      assert_eq!(stamp(at, PLAIN), "30 April 2016, 11:18:25 am");
      let full = Clock {
         hours24: true,
         seconds: false,
         weekday: true,
      };
      assert_eq!(stamp(at, full), "Saturday 30 April 2016, 11:18");
      assert_eq!(stamp(0, PLAIN), "1 January 1970, 12:00:00 am");
      assert_eq!(stamp(12 * 3_600_000, PLAIN), "1 January 1970, 12:00:00 pm");
   }

   #[test]
   fn shifts_to_local_time() {
      let id = 175_928_847_299_117_063;
      let now = 1_462_015_105_796 + 3 * 86_400_000;
      assert_eq!(
         line(id, now, 8 * 3600, PLAIN),
         "Account created: 30 April 2016, 7:18:25 pm (3 days ago)"
      );
   }
}
