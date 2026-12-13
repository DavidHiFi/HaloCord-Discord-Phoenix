//! Picking onboarding answers and telling a fresh join from a server that was already there.

/// Discord's member flag for a member who finished onboarding.
pub const COMPLETED_ONBOARDING: u64 = 1 << 1;
/// How long after joining a server still counts as just joined, in milliseconds.
pub const FRESH_JOIN_MS: u64 = 10 * 60 * 1000;

/// One onboarding question: its id, whether it must be answered, and its answers' ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
   pub id:       u64,
   pub required: bool,
   pub options:  Vec<u64>,
}

/// The next number of a small xorshift generator, so answers can be picked at random.
#[must_use]
pub fn next(seed: u64) -> u64 {
   let mut x = if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed };
   x ^= x << 13;
   x ^= x >> 7;
   x ^= x << 17;
   x
}

/// The answer ids to send. Random mode answers every question with a random answer, the way a
/// person clicking would; otherwise only required questions get an answer, always their last.
#[must_use]
pub fn choose(prompts: &[Prompt], random: bool, seed: u64) -> Vec<u64> {
   let mut state = seed;
   let mut chosen = Vec::new();
   for prompt in prompts {
      if prompt.options.is_empty() || (!prompt.required && !random) {
         continue;
      }
      let at = if random {
         state = next(state);
         usize::try_from(state % prompt.options.len() as u64).unwrap_or(0)
      } else {
         prompt.options.len() - 1
      };
      chosen.push(prompt.options[at]);
   }
   chosen
}

/// The JSON body Discord takes for onboarding answers: the chosen answers, and every question
/// and answer marked as seen at `now` (milliseconds).
#[must_use]
pub fn body(prompts: &[Prompt], chosen: &[u64], now: u64) -> String {
   let seen = |ids: Vec<u64>| {
      let parts: Vec<String> = ids.iter().map(|id| format!("\"{id}\":{now}")).collect();
      format!("{{{}}}", parts.join(","))
   };
   let asked: Vec<&Prompt> = prompts.iter().filter(|prompt| !prompt.options.is_empty()).collect();
   let answers: Vec<String> = chosen.iter().map(|id| format!("\"{id}\"")).collect();
   format!(
      "{{\"onboarding_responses\":[{}],\"onboarding_prompts_seen\":{},\"onboarding_responses_seen\":{}}}",
      answers.join(","),
      seen(asked.iter().map(|prompt| prompt.id).collect()),
      seen(asked.iter().flat_map(|prompt| prompt.options.iter().copied()).collect()),
   )
}

/// Milliseconds since 1970 for an ISO 8601 time like `2026-12-12T10:00:00.123000+00:00`.
#[must_use]
pub fn parse_time(text: &str) -> Option<u64> {
   let bytes = text.as_bytes();
   if bytes.len() < 19 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[13] != b':' {
      return None;
   }
   let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
   let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
   let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
   if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
      return None;
   }
   let mut rest = &text[19..];
   let mut millis = 0;
   if let Some(fraction) = rest.strip_prefix('.') {
      let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
      let first: String = fraction[..digits].chars().chain("000".chars()).take(3).collect();
      millis = first.parse::<i64>().ok()?;
      rest = &fraction[digits..];
   }
   let offset = match rest {
      "" | "Z" => 0,
      _ => {
         let sign = match rest.as_bytes()[0] {
            b'+' => 1,
            b'-' => -1,
            _ => return None,
         };
         let hours = rest.get(1..3)?.parse::<i64>().ok()?;
         let minutes = rest.get(rest.len() - 2..)?.parse::<i64>().ok()?;
         sign * (hours * 60 + minutes) * 60
      },
   };
   let seconds = days(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset;
   u64::try_from(seconds * 1000 + millis).ok()
}

/// Days from 1970-01-01 to the given date.
fn days(year: i64, month: i64, day: i64) -> i64 {
   let year = if month <= 2 { year - 1 } else { year };
   let era = year.div_euclid(400);
   let of_era = year - era * 400;
   let month_index = (month + 9) % 12;
   let of_year = (153 * month_index + 2) / 5 + day - 1;
   let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
   era * 146_097 + of_era_days - 719_468
}

/// What a server event says about the signed-in user's membership.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Joined {
   /// When the user joined, in milliseconds.
   pub at:        Option<u64>,
   /// The member's flags, when the event carried them.
   pub flags:     Option<u64>,
   /// Only previewing the server, not a member.
   pub lurker:    bool,
}

/// Whether a server that just arrived is one the user joined a moment ago and has not finished
/// onboarding in.
#[must_use]
pub fn fresh_join(joined: &Joined, now: u64) -> bool {
   if joined.lurker || joined.flags.is_some_and(|flags| flags & COMPLETED_ONBOARDING != 0) {
      return false;
   }
   joined.at.is_some_and(|at| at <= now + 60_000 && now.saturating_sub(at) <= FRESH_JOIN_MS)
}

/// Why Discord said no, in words.
#[must_use]
pub fn refusal(status: u16) -> String {
   match status {
      401 | 403 => "Discord refused it".to_owned(),
      404 => "the server wasn't found, or you aren't in it".to_owned(),
      429 => "Discord asked to slow down, try again in a moment".to_owned(),
      0 => "no answer from Discord".to_owned(),
      other => format!("Discord answered {other}"),
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   fn prompts() -> Vec<Prompt> {
      vec![
         Prompt { id: 1, required: true, options: vec![10, 11, 12] },
         Prompt { id: 2, required: false, options: vec![20, 21] },
         Prompt { id: 3, required: true, options: vec![] },
      ]
   }

   #[test]
   fn last_answer_mode_answers_only_required_questions() {
      assert_eq!(choose(&prompts(), false, 5), vec![12]);
   }

   #[test]
   fn random_mode_answers_every_question_with_one_of_its_answers() {
      for seed in 0..50 {
         let chosen = choose(&prompts(), true, seed);
         assert_eq!(chosen.len(), 2);
         assert!([10, 11, 12].contains(&chosen[0]));
         assert!([20, 21].contains(&chosen[1]));
      }
   }

   #[test]
   fn random_mode_varies_with_the_seed() {
      let picks: std::collections::BTreeSet<u64> =
         (1..200).map(|seed| choose(&prompts(), true, seed)[0]).collect();
      assert_eq!(picks.len(), 3);
   }

   #[test]
   fn body_marks_questions_and_answers_seen() {
      let text = body(&prompts(), &[12], 7);
      assert_eq!(
         text,
         "{\"onboarding_responses\":[\"12\"],\"onboarding_prompts_seen\":{\"1\":7,\"2\":7},\
          \"onboarding_responses_seen\":{\"10\":7,\"11\":7,\"12\":7,\"20\":7,\"21\":7}}"
      );
   }

   #[test]
   fn body_with_nothing_chosen_is_still_valid() {
      assert_eq!(
         body(&[], &[], 1),
         "{\"onboarding_responses\":[],\"onboarding_prompts_seen\":{},\"onboarding_responses_seen\":{}}"
      );
   }

   #[test]
   fn reads_discord_times() {
      assert_eq!(parse_time("1970-01-01T00:00:00+00:00"), Some(0));
      assert_eq!(parse_time("1970-01-01T00:00:01.5Z"), Some(1500));
      assert_eq!(parse_time("2000-03-01T00:00:00.000000+00:00"), Some(951_868_800_000));
      assert_eq!(parse_time("2026-12-12T10:00:00.123000+00:00"), Some(1_797_069_600_123));
      assert_eq!(parse_time("2026-12-12T12:00:00+02:00"), Some(1_797_069_600_000));
      assert_eq!(parse_time("not a time"), None);
      assert_eq!(parse_time("2026-13-12T10:00:00Z"), None);
   }

   #[test]
   fn fresh_join_needs_a_recent_time() {
      let now = 1_000_000_000;
      let at = |at| Joined { at: Some(at), ..Joined::default() };
      assert!(fresh_join(&at(now - 1000), now));
      assert!(!fresh_join(&at(now - FRESH_JOIN_MS - 1), now));
      assert!(!fresh_join(&Joined::default(), now));
      assert!(fresh_join(&at(now + 1000), now));
      assert!(!fresh_join(&at(now + 3_600_000), now));
   }

   #[test]
   fn fresh_join_skips_lurkers_and_finished_onboarding() {
      let now = 1_000_000_000;
      let lurker = Joined { at: Some(now), lurker: true, ..Joined::default() };
      assert!(!fresh_join(&lurker, now));
      let done = Joined { at: Some(now), flags: Some(COMPLETED_ONBOARDING | 1), ..Joined::default() };
      assert!(!fresh_join(&done, now));
      let started = Joined { at: Some(now), flags: Some(1 << 3), ..Joined::default() };
      assert!(fresh_join(&started, now));
   }
}
