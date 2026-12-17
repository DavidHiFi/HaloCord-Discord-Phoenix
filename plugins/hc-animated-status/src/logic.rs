//! The status list and the settings bytes Discord stores a custom status in.

/// One status in the cycle.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Status {
   pub text:  String,
   /// A plain emoji, or empty for none.
   pub emoji: String,
}

/// The words that show over the button.
#[must_use]
pub const fn label(running: bool) -> &'static str {
   if running { "Animated Status: Running" } else { "Animated Status: Stopped" }
}

/// Reads the list: one status per line, with an optional emoji before a `|`, like `🎮 | Gaming`.
#[must_use]
pub fn parse(text: &str) -> Vec<Status> {
   text
      .lines()
      .filter_map(|line| {
         let (emoji, text) = match line.split_once('|') {
            Some((emoji, text)) => (emoji.trim(), text.trim()),
            None => ("", line.trim()),
         };
         let text: String = text.chars().take(128).collect();
         (!text.is_empty() || !emoji.is_empty()).then(|| Status { text, emoji: emoji.to_owned() })
      })
      .collect()
}

/// Which status comes after `index` in a list of `count`, in order or shuffled by `seed`.
#[must_use]
pub fn next(index: usize, count: usize, shuffle: bool, seed: u64) -> usize {
   if count <= 1 {
      return 0;
   }
   if !shuffle {
      return (index + 1) % count;
   }
   let hop = usize::try_from(seed % (count as u64 - 1)).unwrap_or(0) + 1;
   (index + hop) % count
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[must_use]
pub fn base64(bytes: &[u8]) -> String {
   let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
   for chunk in bytes.chunks(3) {
      let word = chunk.iter().enumerate().fold(0u32, |word, (at, byte)| word | u32::from(*byte) << (16 - 8 * at));
      for at in 0..4 {
         if at <= chunk.len() {
            out.push(char::from(ALPHABET[(word >> (18 - 6 * at)) as usize & 63]));
         } else {
            out.push('=');
         }
      }
   }
   out
}

fn varint(out: &mut Vec<u8>, mut value: u64) {
   while value >= 0x80 {
      out.push(u8::try_from(value & 0x7F).unwrap_or_default() | 0x80);
      value >>= 7;
   }
   out.push(u8::try_from(value).unwrap_or_default());
}

fn bytes_field(out: &mut Vec<u8>, field: u64, bytes: &[u8]) {
   varint(out, field << 3 | 2);
   varint(out, bytes.len() as u64);
   out.extend_from_slice(bytes);
}

fn fixed_field(out: &mut Vec<u8>, field: u64, value: u64) {
   varint(out, field << 3 | 1);
   out.extend_from_slice(&value.to_le_bytes());
}

/// Discord's settings with only the custom status in them, every field written so the old
/// status is replaced whole. It never expires on its own.
#[must_use]
pub fn encode(status: &Status, created_at: u64) -> Vec<u8> {
   let mut custom = Vec::new();
   bytes_field(&mut custom, 1, status.text.as_bytes());
   fixed_field(&mut custom, 2, 0);
   bytes_field(&mut custom, 3, status.emoji.as_bytes());
   fixed_field(&mut custom, 4, 0);
   fixed_field(&mut custom, 5, created_at);
   let mut settings = Vec::new();
   bytes_field(&mut settings, 2, &custom);
   let mut out = Vec::new();
   bytes_field(&mut out, 11, &settings);
   out
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn names_the_state() {
      assert_eq!(label(true), "Animated Status: Running");
      assert_eq!(label(false), "Animated Status: Stopped");
   }

   #[test]
   fn parses_lines() {
      let list = parse("Hello\n\n x | Busy \n|\n");
      assert_eq!(list, vec![
         Status { text: "Hello".to_owned(), emoji: String::new() },
         Status { text: "Busy".to_owned(), emoji: "x".to_owned() },
      ]);
   }

   #[test]
   fn steps_through() {
      assert_eq!(next(0, 3, false, 0), 1);
      assert_eq!(next(2, 3, false, 0), 0);
      assert_eq!(next(0, 1, true, 7), 0);
      for seed in 0..20 {
         assert_ne!(next(1, 4, true, seed), 1);
      }
   }

   #[test]
   fn encodes_like_discord() {
      assert_eq!(base64(b"Man"), "TWFu");
      assert_eq!(base64(b"Ma"), "TWE=");
      let bytes = encode(&Status { text: "hi".to_owned(), emoji: String::new() }, 0);
      assert_eq!(bytes[0], 11 << 3 | 2);
      assert!(bytes.windows(2).any(|pair| pair == b"hi"));
   }
}
