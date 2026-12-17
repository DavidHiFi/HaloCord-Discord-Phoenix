//! Message Reminders' list, times and saved form. Std only, so it tests on the host.

use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reminder {
   pub message:   u64,
   pub channel:   u64,
   /// `None` in DMs.
   pub guild:     Option<u64>,
   pub author:    String,
   pub content:   String,
   /// Milliseconds since 1970.
   pub remind_at: u64,
}

/// The original's choices, in its order.
pub const PRESETS: [&str; 5] = ["In 30 minutes", "In 1 hour", "In 3 hours", "This evening", "Tomorrow morning"];

const MINUTE: u64 = 60_000;
const DAY: u64 = 86_400_000;

/// Today's `hour` o'clock local time plus `days`, from `now` and the local offset in seconds.
fn at_hour(now: u64, offset: i64, hour: u64, days: u64) -> u64 {
   let shift = offset * 1000;
   let local = now.saturating_add_signed(shift);
   let midnight = local - local % DAY;
   (midnight + hour * 3_600_000 + days * DAY).saturating_add_signed(-shift)
}

/// When preset `pick` comes due.
#[must_use]
pub fn preset(pick: usize, now: u64, offset: i64) -> Option<u64> {
   Some(match pick {
      0 => now + 30 * MINUTE,
      1 => now + 60 * MINUTE,
      2 => now + 180 * MINUTE,
      3 => {
         let today = at_hour(now, offset, 18, 0);
         if today > now { today } else { at_hour(now, offset, 18, 1) }
      },
      4 => at_hour(now, offset, 9, 1),
      _ => return None,
   })
}

/// The first `limit` letters of `text`, as the original kept.
#[must_use]
pub fn cut(text: &str, limit: usize) -> String {
   text.chars().take(limit).collect()
}

/// Reminders due by `now`, and the rest.
#[must_use]
pub fn split(list: Vec<Reminder>, now: u64) -> (Vec<Reminder>, Vec<Reminder>) {
   list.into_iter().partition(|reminder| reminder.remind_at <= now)
}

/// Days since 1970 as a year, month and day (Howard Hinnant's civil calendar sum).
fn civil(days: i64) -> (i64, u32, u32) {
   let shifted = days + 719_468;
   let era = shifted.div_euclid(146_097);
   let day_of_era = shifted - era * 146_097;
   let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
   let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
   let march_month = (5 * day_of_year + 2) / 153;
   let day = day_of_year - (153 * march_month + 2) / 5 + 1;
   let month = if march_month < 10 { march_month + 3 } else { march_month - 9 };
   let year = year_of_era + era * 400 + i64::from(month <= 2);
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a day and month always fit")]
   (year, month as u32, day as u32)
}

/// `18/12/2026, 6:00 pm` in local time.
#[must_use]
pub fn clock(at: u64, offset: i64) -> String {
   #[expect(clippy::cast_possible_wrap, reason = "milliseconds since 1970 fit an i64 for ages")]
   let local = at as i64 / 1000 + offset;
   let (year, month, day) = civil(local.div_euclid(86_400));
   let seconds = local.rem_euclid(86_400);
   let (hour, minute) = (seconds / 3600, seconds % 3600 / 60);
   let half = if hour < 12 { "am" } else { "pm" };
   let shown = match hour % 12 {
      0 => 12,
      other => other,
   };
   format!("{day}/{month}/{year}, {shown}:{minute:02} {half}")
}

fn quote(text: &str) -> String {
   let mut out = String::from("\"");
   for letter in text.chars() {
      match letter {
         '"' => out.push_str("\\\""),
         '\\' => out.push_str("\\\\"),
         '\n' => out.push_str("\\n"),
         '\r' => out.push_str("\\r"),
         '\t' => out.push_str("\\t"),
         letter if u32::from(letter) < 0x20 => {
            let _ = write!(out, "\\u{:04x}", u32::from(letter));
         },
         letter => out.push(letter),
      }
   }
   out.push('"');
   out
}

/// The list as JSON, ids as text so they keep every digit.
#[must_use]
pub fn save(list: &[Reminder]) -> String {
   let rows: Vec<String> = list
      .iter()
      .map(|reminder| {
         let guild = reminder.guild.map_or_else(|| "null".to_owned(), |guild| quote(&guild.to_string()));
         format!(
            "{{\"id\":{},\"messageId\":{},\"channelId\":{},\"guildId\":{guild},\"author\":{},\"content\":{},\"remindAt\":{}}}",
            quote(&format!("{}-{}", reminder.message, reminder.remind_at)),
            quote(&reminder.message.to_string()),
            quote(&reminder.channel.to_string()),
            quote(&reminder.author),
            quote(&reminder.content),
            reminder.remind_at,
         )
      })
      .collect();
   format!("[{}]", rows.join(","))
}

#[cfg(test)]
mod tests {
   use super::*;

   /// 2026-12-18 10:00 in Sydney (UTC+11), as milliseconds since 1970.
   const NOW: u64 = 1_797_548_400_000;
   const SYDNEY: i64 = 11 * 3600;

   #[test]
   fn reads_the_clock() {
      assert_eq!(clock(NOW, SYDNEY), "18/12/2026, 10:00 am");
      assert_eq!(clock(0, 0), "1/1/1970, 12:00 am");
   }

   #[test]
   fn evening_is_today_until_six() {
      let evening = preset(3, NOW, SYDNEY).unwrap();
      assert_eq!(clock(evening, SYDNEY), "18/12/2026, 6:00 pm");
      let late = NOW + 9 * 3_600_000;
      assert_eq!(clock(preset(3, late, SYDNEY).unwrap(), SYDNEY), "19/12/2026, 6:00 pm");
   }

   #[test]
   fn morning_is_tomorrow_at_nine() {
      assert_eq!(clock(preset(4, NOW, SYDNEY).unwrap(), SYDNEY), "19/12/2026, 9:00 am");
      assert_eq!(preset(0, NOW, 0), Some(NOW + 1_800_000));
      assert_eq!(preset(5, NOW, 0), None);
   }

   #[test]
   fn splits_what_is_due() {
      let make = |at| Reminder { message: 1, channel: 2, guild: None, author: String::new(), content: String::new(), remind_at: at };
      let (due, kept) = split(vec![make(5), make(15)], 10);
      assert_eq!((due.len(), kept.len()), (1, 1));
   }

   #[test]
   fn saves_as_json() {
      let one = Reminder { message: 7, channel: 8, guild: None, author: "a\"b".to_owned(), content: "hi\n".to_owned(), remind_at: 9 };
      assert_eq!(
         save(&[one]),
         r#"[{"id":"7-9","messageId":"7","channelId":"8","guildId":null,"author":"a\"b","content":"hi\n","remindAt":9}]"#
      );
      assert_eq!(cut("abcdef", 3), "abc");
   }
}
