//! Choosing answers for a server's onboarding questions.

/// One onboarding question and the ids of its options, in the order Discord lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
   pub id:       String,
   pub required: bool,
   pub options:  Vec<String>,
}

/// How questions get answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answers {
   /// Every question, each with a random option.
   Random,
   /// Only the required questions, each with its last option.
   RequiredLast,
}

/// What `POST /guilds/{id}/onboarding-responses` sends.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reply {
   pub responses:      Vec<String>,
   pub prompts_seen:   Vec<String>,
   pub responses_seen: Vec<String>,
}

/// A small xorshift generator; the answers only need to vary, not be secret.
pub struct Dice(u64);

impl Dice {
   #[must_use]
   pub fn new(seed: u64) -> Self {
      Self(seed | 1)
   }

   pub fn below(&mut self, count: usize) -> usize {
      let mut x = self.0;
      x ^= x << 13;
      x ^= x >> 7;
      x ^= x << 17;
      self.0 = x;
      usize::try_from(x % count.max(1) as u64).unwrap_or(0)
   }
}

/// The answers for `prompts`; questions without options are skipped.
#[must_use]
pub fn reply(prompts: &[Prompt], answers: Answers, dice: &mut Dice) -> Reply {
   let mut out = Reply::default();
   for prompt in prompts.iter().filter(|prompt| !prompt.options.is_empty()) {
      out.prompts_seen.push(prompt.id.clone());
      out.responses_seen.extend(prompt.options.iter().cloned());
      let pick = match answers {
         Answers::Random => dice.below(prompt.options.len()),
         Answers::RequiredLast if prompt.required => prompt.options.len() - 1,
         Answers::RequiredLast => continue,
      };
      out.responses.push(prompt.options[pick].clone());
   }
   out
}

/// Milliseconds since 1970 for an ISO 8601 time such as `2026-12-11T09:30:00.123+00:00`.
/// The offset is ignored: Discord sends UTC.
#[must_use]
pub fn parse_time(text: &str) -> Option<u64> {
   let digits = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
   let (year, month, day) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
   let (hour, minute, second) = (digits(11..13)?, digits(14..16)?, digits(17..19)?);
   if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
      return None;
   }
   let millis = text
      .get(19..)
      .and_then(|rest| rest.strip_prefix('.'))
      .map(|rest| rest.chars().take_while(char::is_ascii_digit).take(3).collect::<String>())
      .and_then(|frac| format!("{frac:0<3}").parse::<i64>().ok())
      .unwrap_or(0);
   let y = if month <= 2 { year - 1 } else { year };
   let era = y.div_euclid(400);
   let yoe = y - era * 400;
   let mp = (month + 9) % 12;
   let doy = (153 * mp + 2) / 5 + day - 1;
   let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
   let days = era * 146_097 + doe - 719_468;
   let ms = ((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000 + millis;
   u64::try_from(ms).ok()
}

/// Whether a server joined at `joined` (from `GUILD_CREATE`) was joined just now, rather
/// than loaded again on start.
#[must_use]
pub fn fresh_join(joined: Option<&str>, now_ms: u64, window_ms: u64) -> bool {
   joined.and_then(parse_time).is_some_and(|at| now_ms.saturating_sub(at) <= window_ms)
}

#[cfg(test)]
mod tests {
   use super::*;

   fn prompts() -> Vec<Prompt> {
      vec![
         Prompt { id: "1".into(), required: true, options: vec!["a".into(), "b".into()] },
         Prompt { id: "2".into(), required: false, options: vec!["c".into(), "d".into(), "e".into()] },
         Prompt { id: "3".into(), required: true, options: vec![] },
      ]
   }

   #[test]
   fn required_last_answers_only_required() {
      let reply = reply(&prompts(), Answers::RequiredLast, &mut Dice::new(7));
      assert_eq!(reply.responses, ["b"]);
      assert_eq!(reply.prompts_seen, ["1", "2"]);
      assert_eq!(reply.responses_seen, ["a", "b", "c", "d", "e"]);
   }

   #[test]
   fn random_answers_every_question_once() {
      for seed in 0..50 {
         let reply = reply(&prompts(), Answers::Random, &mut Dice::new(seed));
         assert_eq!(reply.responses.len(), 2);
         assert!(["a", "b"].contains(&reply.responses[0].as_str()));
         assert!(["c", "d", "e"].contains(&reply.responses[1].as_str()));
      }
   }

   #[test]
   fn reads_discord_times() {
      assert_eq!(parse_time("1970-01-01T00:00:00+00:00"), Some(0));
      assert_eq!(parse_time("2000-03-01T00:00:01.5+00:00"), Some(951_868_801_500));
      assert_eq!(parse_time("2026-12-11T09:30:00.123456+00:00"), Some(1_796_981_400_123));
      assert_eq!(parse_time("nope"), None);
   }

   #[test]
   fn tells_fresh_joins() {
      let at = parse_time("2026-12-11T09:30:00+00:00").unwrap();
      assert!(fresh_join(Some("2026-12-11T09:30:00+00:00"), at + 30_000, 120_000));
      assert!(!fresh_join(Some("2026-12-11T09:30:00+00:00"), at + 600_000, 120_000));
      assert!(!fresh_join(None, at, 120_000));
   }
}
