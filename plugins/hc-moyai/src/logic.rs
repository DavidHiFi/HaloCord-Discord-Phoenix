//! Counting moyais and making the boom, apart from the Sunbird calls, so it is tested on the host.

pub const MOYAI: &str = "\u{1f5ff}";

/// Samples a second in the made boom.
const RATE: u32 = 22_050;

/// How many moyais `text` holds: each 🗿 and each custom emoji named like
/// `moyai` or `moai`, as `<:name:id>` or `<a:name:id>`, at most `most`.
#[must_use]
pub fn count(text: &str, most: usize) -> usize {
   let plain = text.matches(MOYAI).count();
   let custom = custom_emojis(text).filter(|name| moyai_name(name)).count();
   (plain + custom).min(most)
}

/// The names of the `<a?:name:id>` custom emojis in `text`, where the id is
/// 17 to 20 digits.
fn custom_emojis(text: &str) -> impl Iterator<Item = &str> {
   text.split('<').skip(1).filter_map(|rest| {
      let rest = rest.strip_prefix("a:").or_else(|| rest.strip_prefix(':'))?;
      let (name, rest) = rest.split_once(':')?;
      let (id, _) = rest.split_once('>')?;
      let name_ok = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
      let id_ok = (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
      (name_ok && id_ok).then_some(name)
   })
}

/// A custom emoji name the original matched with `\w*moy?ai\w*`.
fn moyai_name(name: &str) -> bool {
   let lower = name.to_ascii_lowercase();
   lower.contains("moyai") || lower.contains("moai")
}

/// Whether a reaction or voice effect emoji is a moyai.
#[must_use]
pub fn is_moyai(emoji: &str) -> bool {
   let lower = emoji.to_lowercase();
   lower == MOYAI || lower.contains("moyai") || lower.contains("moai")
}

/// A volume setting as the 0 to 100 that `play-sound` takes.
#[must_use]
pub fn volume(percent: f64) -> u8 {
   if !percent.is_finite() {
      return 50;
   }
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0..=100")]
   let volume = percent.clamp(0.0, 100.0).round() as u8;
   volume
}

/// A count setting as a whole number from 1 to `most`.
#[must_use]
pub fn whole(value: f64, most: usize) -> usize {
   if !value.is_finite() {
      return 1;
   }
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
   let value = value.clamp(1.0, most as f64).round() as usize;
   value
}

/// Where an event came from, for [`admit`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Event {
   /// The event's channel, when it carries one.
   pub channel: Option<u64>,
   /// The channel open on screen.
   pub open:    Option<u64>,
   pub bot:     bool,
   pub blocked: bool,
   pub mine:    bool,
   /// A voice effect, which only reaches you in your own call.
   pub voice:   bool,
}

/// The switches that decide which moyais boom.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
   pub any_channel:    bool,
   pub ignore_bots:    bool,
   pub ignore_blocked: bool,
   pub ignore_mine:    bool,
}

/// Whether an event passes the switches.
#[must_use]
pub fn admit(event: &Event, rules: &Rules) -> bool {
   if (rules.ignore_bots && event.bot)
      || (rules.ignore_blocked && event.blocked)
      || (rules.ignore_mine && event.mine)
   {
      return false;
   }
   event.voice || rules.any_channel || (event.channel.is_some() && event.channel == event.open)
}

/// The boom's shape.
#[derive(Clone, Copy, Debug)]
pub struct Boom {
   /// How many booms, one after another.
   pub count: usize,
   /// The low note, in hertz.
   pub pitch: f64,
   /// How long each boom rings, in milliseconds.
   pub ring:  f64,
   /// The time from one boom's start to the next, in milliseconds.
   pub gap:   f64,
}

impl Boom {
   /// The setting values made safe: pitch 30 to 400 Hz, ring 80 to 3000 ms, gap 60 to 2000 ms.
   #[must_use]
   pub fn clamped(self) -> Self {
      let safe = |value: f64, low: f64, high: f64, fallback: f64| {
         if value.is_finite() { value.clamp(low, high) } else { fallback }
      };
      Self {
         count: self.count.clamp(1, 30),
         pitch: safe(self.pitch, 30.0, 400.0, 70.0),
         ring:  safe(self.ring, 80.0, 3000.0, 900.0),
         gap:   safe(self.gap, 60.0, 2000.0, 300.0),
      }
   }
}

/// A WAV of `boom.count` booms: a falling low sine with a click on top, each fading out, mixed
/// where they overlap. Mono 16-bit, well under the 4 MiB `play-sound` takes.
#[must_use]
pub fn wav(boom: Boom) -> Vec<u8> {
   let boom = boom.clamped();
   let rate = f64::from(RATE);
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped above")]
   let (ring, gap) = ((rate * boom.ring / 1000.0) as usize, (rate * boom.gap / 1000.0) as usize);
   let total = gap * (boom.count - 1) + ring;
   let mut mix = vec![0.0_f64; total];
   for n in 0..boom.count {
      let start = n * gap;
      let mut phase = 0.0;
      for i in 0..ring {
         #[expect(clippy::cast_precision_loss, reason = "small sample counts")]
         let (t, done) = (i as f64 / rate, i as f64 / ring as f64);
         // The note drops from twice the pitch to the pitch in the first tenth of a second.
         let freq = boom.pitch * (1.0 + (-t * 30.0).exp());
         phase += std::f64::consts::TAU * freq / rate;
         let attack = (t / 0.004).min(1.0);
         let fade = (1.0 - done).powi(3);
         let click = (-t * 300.0).exp() * (phase * 7.0).sin() * 0.35;
         mix[start + i] += (phase.sin() + 0.3 * (phase * 2.0).sin() + click) * attack * fade;
      }
   }
   let peak = mix.iter().fold(0.0_f64, |high, sample| high.max(sample.abs())).max(1.0);
   let data = u32::try_from(total * 2).unwrap_or(u32::MAX);
   let mut out = Vec::with_capacity(44 + total * 2);
   out.extend_from_slice(b"RIFF");
   out.extend_from_slice(&(36 + data).to_le_bytes());
   out.extend_from_slice(b"WAVEfmt ");
   out.extend_from_slice(&16u32.to_le_bytes());
   out.extend_from_slice(&1u16.to_le_bytes());
   out.extend_from_slice(&1u16.to_le_bytes());
   out.extend_from_slice(&RATE.to_le_bytes());
   out.extend_from_slice(&(RATE * 2).to_le_bytes());
   out.extend_from_slice(&2u16.to_le_bytes());
   out.extend_from_slice(&16u16.to_le_bytes());
   out.extend_from_slice(b"data");
   out.extend_from_slice(&data.to_le_bytes());
   for sample in mix {
      #[expect(clippy::cast_possible_truncation, reason = "kept inside i16")]
      let sample = (sample / peak * 0.9 * f64::from(i16::MAX)) as i16;
      out.extend_from_slice(&sample.to_le_bytes());
   }
   out
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn counts_plain_and_custom() {
      assert_eq!(count("hi", 10), 0);
      assert_eq!(count("🗿", 10), 1);
      assert_eq!(count("🗿🗿 and 🗿", 10), 3);
      assert_eq!(count("<:moyai:123456789012345678>", 10), 1);
      assert_eq!(count("<a:bigMoai_spin:12345678901234567890>", 10), 1);
      assert_eq!(count("<:moai:123>", 10), 0, "id too short");
      assert_eq!(count("<:smile:123456789012345678>", 10), 0);
      assert_eq!(count("<:mo ai:123456789012345678>", 10), 0);
      assert_eq!(count(&"🗿".repeat(30), 10), 10);
      assert_eq!(count(&"🗿".repeat(30), 3), 3);
   }

   #[test]
   fn reaction_names() {
      assert!(is_moyai("🗿"));
      assert!(is_moyai("MOYAI_dance"));
      assert!(is_moyai("moai"));
      assert!(!is_moyai("thumbsup"));
   }

   #[test]
   fn settings_clamp() {
      assert_eq!(volume(50.0), 50);
      assert_eq!(volume(150.0), 100);
      assert_eq!(volume(-3.0), 0);
      assert_eq!(volume(f64::NAN), 50);
      assert_eq!(whole(0.0, 10), 1);
      assert_eq!(whole(4.4, 10), 4);
      assert_eq!(whole(99.0, 10), 10);
      let wild = Boom { count: 99, pitch: f64::NAN, ring: 1.0, gap: 1e9 }.clamped();
      assert_eq!(wild.count, 30);
      assert!((wild.pitch - 70.0).abs() < f64::EPSILON);
      assert!((wild.ring - 80.0).abs() < f64::EPSILON);
      assert!((wild.gap - 2000.0).abs() < f64::EPSILON);
   }

   const OPEN: Rules =
      Rules { any_channel: false, ignore_bots: true, ignore_blocked: true, ignore_mine: false };

   #[test]
   fn only_the_open_channel() {
      let here = Event { channel: Some(5), open: Some(5), ..Event::default() };
      let there = Event { channel: Some(6), open: Some(5), ..Event::default() };
      assert!(admit(&here, &OPEN));
      assert!(!admit(&there, &OPEN));
      assert!(admit(&there, &Rules { any_channel: true, ..OPEN }));
      assert!(!admit(&Event { channel: None, open: None, ..Event::default() }, &OPEN));
      assert!(admit(&Event { voice: true, ..Event::default() }, &OPEN), "voice effects skip the channel check");
   }

   #[test]
   fn people_left_out() {
      let here = Event { channel: Some(5), open: Some(5), ..Event::default() };
      assert!(!admit(&Event { bot: true, ..here }, &OPEN));
      assert!(!admit(&Event { blocked: true, ..here }, &OPEN));
      assert!(admit(&Event { mine: true, ..here }, &OPEN));
      assert!(!admit(&Event { mine: true, ..here }, &Rules { ignore_mine: true, ..OPEN }));
      assert!(admit(&Event { bot: true, ..here }, &Rules { ignore_bots: false, ..OPEN }));
   }

   #[test]
   fn boom_is_a_wav() {
      let one = wav(Boom { count: 1, pitch: 70.0, ring: 900.0, gap: 300.0 });
      assert_eq!(&one[..4], b"RIFF");
      assert_eq!(&one[8..16], b"WAVEfmt ");
      let data = u32::from_le_bytes(one[40..44].try_into().unwrap()) as usize;
      assert_eq!(one.len(), 44 + data);
      let many = wav(Boom { count: 30, pitch: 70.0, ring: 3000.0, gap: 2000.0 });
      assert!(many.len() < 4 * 1024 * 1024, "{} bytes", many.len());
      assert!(many.len() > one.len());
      let loudest = one[44..]
         .chunks_exact(2)
         .map(|pair| i16::from_le_bytes([pair[0], pair[1]]).unsigned_abs())
         .max()
         .unwrap();
      assert!(loudest > 20_000, "boom is loud enough: {loudest}");
   }
}
