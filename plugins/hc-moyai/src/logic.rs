//! Counting moyais, apart from the Sunbird calls, so it is tested on the host.

pub const MOYAI: &str = "\u{1f5ff}";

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

/// Whether `bytes` start like a WAV file.
#[must_use]
pub fn looks_like_wav(bytes: &[u8]) -> bool {
   bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE"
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
   }

   #[test]
   fn wav_check() {
      assert!(looks_like_wav(b"RIFF\0\0\0\0WAVEfmt "));
      assert!(!looks_like_wav(b"ID3\x04\0\0\0\0\0\0\0\0\0"));
   }
}
