//! Pure parts of Animalese: which clip each letter plays, mixing them, and reading and writing WAV.

/// How many clips a sound set has: a to z, then sh, th, a blip for `, ?`, and one spare.
pub const CLIPS: usize = 30;
const SH: usize = 26;
const TH: usize = 27;
const PAUSE: usize = 29;

/// The clip numbers, from 0, that `text` says, the way Equicord's Animalese reads it: `sh` and
/// `th` are one sound, a doubled letter says once, commas and question marks blip, and anything
/// else is silent.
#[must_use]
pub fn clips(text: &str) -> Vec<usize> {
   let chars: Vec<char> = text.to_lowercase().chars().collect();
   let mut out = Vec::new();
   let mut at = 0;
   while at < chars.len() {
      let ch = chars[at];
      let next = chars.get(at + 1).copied();
      let before = at.checked_sub(1).map(|back| chars[back]);
      if ch == 's' && next == Some('h') {
         out.push(SH);
         at += 2;
         continue;
      }
      if ch == 't' && next == Some('h') {
         out.push(TH);
         at += 2;
         continue;
      }
      if ch == ',' || ch == '?' {
         out.push(PAUSE);
      } else if before != Some(ch) && ch.is_ascii_lowercase() {
         out.push(ch as usize - 'a' as usize);
      }
      at += 1;
   }
   out
}

/// Whether a message is left quiet: empty, too long, or holding a link.
#[must_use]
pub fn skip(text: &str, most: usize) -> bool {
   let text = text.trim();
   text.is_empty() || text.chars().count() > most || text.contains("http://") || text.contains("https://")
}

/// A small random number source, seeded from the clock, for the pitch wobble.
pub struct Wobble(u64);

impl Wobble {
   #[must_use]
   pub const fn new(seed: u64) -> Self {
      Self(seed | 1)
   }

   /// A number from 0 to 1.
   pub fn next(&mut self) -> f64 {
      self.0 ^= self.0 << 13;
      self.0 ^= self.0 >> 7;
      self.0 ^= self.0 << 17;
      #[expect(clippy::cast_precision_loss, reason = "53 bits is plenty for a wobble")]
      let value = (self.0 >> 11) as f64 / (1u64 << 53) as f64;
      value
   }
}

/// How the voice sounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Voice {
   /// 1 is Equicord's normal speed; each letter takes 90 ms divided by this.
   pub speed:  f64,
   /// 1 is normal; each clip is squeezed by 2.8 times this.
   pub pitch:  f64,
   /// How much each letter's pitch wanders, 0.15 in the original.
   pub wobble: f64,
   /// Questions rise at the end.
   pub rise:   bool,
}

impl Voice {
   #[must_use]
   pub fn clamped(self) -> Self {
      let fix = |value: f64, low: f64, high: f64, fallback: f64| if value.is_finite() { value.clamp(low, high) } else { fallback };
      Self {
         speed:  fix(self.speed, 0.25, 4.0, 1.0),
         pitch:  fix(self.pitch, 0.25, 3.0, 1.0),
         wobble: fix(self.wobble, 0.0, 1.0, 0.15),
         rise:   self.rise,
      }
   }
}

/// Lays each letter's clip into its own slot, sped up by the pitch, the way the original does.
#[must_use]
pub fn mix(set: &[Vec<i16>], said: &[usize], voice: Voice, rate: u32, question: bool, wobble: &mut Wobble) -> Vec<i16> {
   if said.is_empty() {
      return Vec::new();
   }
   let voice = voice.clamped();
   let rate = f64::from(rate);
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "positive and small")]
   let slot = (rate * (0.09 / voice.speed)).floor().max(1.0) as usize;
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "positive and small")]
   let total = ((rate * 0.1 * said.len() as f64).floor() as usize).max(slot * said.len());
   let mut out = vec![0i16; total];
   #[expect(clippy::cast_precision_loss, reason = "message lengths are small")]
   let count = said.len() as f64;
   for (index, clip) in said.iter().enumerate() {
      let Some(input) = set.get(*clip).filter(|input| !input.is_empty()) else {
         continue;
      };
      let mut shift = 2.8 * voice.pitch + wobble.next() * voice.wobble;
      #[expect(clippy::cast_precision_loss, reason = "message lengths are small")]
      let place = index as f64;
      if question && voice.rise && place >= count * 0.8 {
         shift += (place - count * 0.8) / (count * 0.2) * 0.1 + 0.1;
      }
      #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "positive and bounded by the clip")]
      let length = (input.len() as f64 / shift).floor() as usize;
      let start = index * slot;
      for step in 0..length {
         #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "positive and bounded by the clip")]
         let from = (step as f64 * shift).floor() as usize;
         if let (Some(sample), Some(target)) = (input.get(from), out.get_mut(start + step)) {
            *target = *sample;
         }
      }
   }
   out
}

/// The samples of a mono 16-bit PCM WAV file, or none for any other kind.
#[must_use]
pub fn read_wav(bytes: &[u8]) -> Option<(u32, Vec<i16>)> {
   if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
      return None;
   }
   let mut at = 12;
   let mut format = None;
   while at + 8 <= bytes.len() {
      let id = &bytes[at..at + 4];
      let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
      let body = bytes.get(at + 8..(at + 8).checked_add(size)?.min(bytes.len()))?;
      if id == b"fmt " && body.len() >= 16 {
         let kind = u16::from_le_bytes([body[0], body[1]]);
         let channels = u16::from_le_bytes([body[2], body[3]]);
         let rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
         let bits = u16::from_le_bytes([body[14], body[15]]);
         format = Some((kind, channels, rate, bits));
      } else if id == b"data" {
         let (1, channels, rate, 16) = format? else {
            return None;
         };
         let channels = usize::from(channels.max(1));
         let samples = body.chunks_exact(2 * channels).map(|frame| i16::from_le_bytes([frame[0], frame[1]])).collect();
         return Some((rate, samples));
      }
      at += 8 + size + (size & 1);
   }
   None
}

/// A mono 16-bit WAV file of `samples` played at `rate`.
#[must_use]
pub fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
   let data = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX);
   let mut out = Vec::with_capacity(44 + samples.len() * 2);
   out.extend_from_slice(b"RIFF");
   out.extend_from_slice(&(36u32.saturating_add(data)).to_le_bytes());
   out.extend_from_slice(b"WAVEfmt ");
   out.extend_from_slice(&16u32.to_le_bytes());
   out.extend_from_slice(&1u16.to_le_bytes());
   out.extend_from_slice(&1u16.to_le_bytes());
   out.extend_from_slice(&rate.to_le_bytes());
   out.extend_from_slice(&(rate * 2).to_le_bytes());
   out.extend_from_slice(&2u16.to_le_bytes());
   out.extend_from_slice(&16u16.to_le_bytes());
   out.extend_from_slice(b"data");
   out.extend_from_slice(&data.to_le_bytes());
   for sample in samples {
      out.extend_from_slice(&sample.to_le_bytes());
   }
   out
}

/// The rate to label the mix with, so it also plays faster by the pitch, like the original's
/// playback rate.
#[must_use]
pub fn play_rate(rate: u32, pitch: f64) -> u32 {
   let pitch = if pitch.is_finite() { pitch.clamp(0.25, 3.0) } else { 1.0 };
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped above")]
   let out = (f64::from(rate) * pitch).round() as u32;
   out.clamp(4000, 192_000)
}

/// The file name of clip `index` (from 0) in a sound set.
#[must_use]
pub fn clip_name(index: usize) -> String {
   format!("sound{:02}.wav", index + 1)
}

/// A whole number setting, clamped.
#[must_use]
pub fn whole(value: f64, low: u32, high: u32, fallback: u32) -> u32 {
   if !value.is_finite() {
      return fallback;
   }
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped first")]
   let value = value.round().clamp(f64::from(low), f64::from(high)) as u32;
   value
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn letters_to_clips() {
      assert_eq!(clips("Hi"), [7, 8]);
      assert_eq!(clips("shoo"), [SH, 14]);
      assert_eq!(clips("the"), [TH, 4]);
      assert_eq!(clips("a, b?"), [0, PAUSE, 1, PAUSE]);
      assert_eq!(clips("1 2 3 !"), Vec::<usize>::new());
      assert_eq!(clips("ÄBC"), [1, 2]);
   }

   #[test]
   fn quiet_messages() {
      assert!(skip("   ", 50));
      assert!(skip("see https://x.y", 50));
      assert!(skip("abcdef", 5));
      assert!(!skip("hello", 5));
   }

   #[test]
   fn wobble_stays_in_range() {
      let mut wobble = Wobble::new(42);
      for _ in 0..1000 {
         let value = wobble.next();
         assert!((0.0..1.0).contains(&value));
      }
   }

   #[test]
   fn mix_has_one_slot_per_letter() {
      let set: Vec<Vec<i16>> = (0..CLIPS).map(|clip| vec![i16::try_from(clip).unwrap() + 1; 4410]).collect();
      let voice = Voice { speed: 1.0, pitch: 1.0, wobble: 0.0, rise: true };
      let out = mix(&set, &[0, 1, 2], voice, 44_100, false, &mut Wobble::new(1));
      assert_eq!(out.len(), 13_230);
      assert_eq!(out[0], 1);
      assert_eq!(out[3969], 2);
      assert_eq!(out[7938], 3);
      assert!(mix(&set, &[], voice, 44_100, false, &mut Wobble::new(1)).is_empty());
   }

   #[test]
   fn voice_clamps() {
      let voice = Voice { speed: f64::NAN, pitch: 99.0, wobble: -1.0, rise: false }.clamped();
      assert_eq!((voice.speed, voice.pitch, voice.wobble), (1.0, 3.0, 0.0));
      assert_eq!(play_rate(44_100, 2.0), 88_200);
      assert_eq!(play_rate(44_100, f64::NAN), 44_100);
      assert_eq!(whole(500.0, 0, 100, 50), 100);
   }

   #[test]
   fn wav_round_trip() {
      let samples = [0i16, 1000, -1000, i16::MAX];
      let bytes = wav(&samples, 22_050);
      assert_eq!(bytes.len(), 44 + 8);
      assert_eq!(read_wav(&bytes), Some((22_050, samples.to_vec())));
      assert_eq!(read_wav(b"nope"), None);
      assert_eq!(clip_name(0), "sound01.wav");
      assert_eq!(clip_name(29), "sound30.wav");
   }
}
