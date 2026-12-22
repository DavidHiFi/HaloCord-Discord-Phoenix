//! Clean Channel Name's logic: what a decorated channel name becomes.

/// Which clean-ups run.
#[derive(Clone, Copy, Debug)]
#[expect(clippy::struct_excessive_bools, reason = "one switch per setting")]
pub struct Steps {
   /// Fancy letters (𝐛𝐨𝐥𝐝, ｆｕｌｌｗｉｄｔｈ, ⓒⓘⓡⓒⓛⓔⓓ) become plain ones.
   pub fonts:      bool,
   /// Small capitals (ᴄʜᴀᴛ) become plain lower case.
   pub small_caps: bool,
   /// Emojis go, with the joiner or skin tone stuck to each.
   pub emoji:      bool,
   /// Bars and other symbols become the separator.
   pub symbols:    bool,
}

impl Default for Steps {
   fn default() -> Self {
      Self {
         fonts:      true,
         small_caps: true,
         emoji:      true,
         symbols:    true,
      }
   }
}

/// Discord's channel types whose names may hold spaces: voice (2), category (4) and stage (13).
#[must_use]
pub const fn spaced(kind: u64) -> bool {
   matches!(kind, 2 | 4 | 13)
}

const SMALL_CAPS: &[(char, char)] = &[
   ('ᴀ', 'a'),
   ('ʙ', 'b'),
   ('ᴄ', 'c'),
   ('ᴅ', 'd'),
   ('ᴇ', 'e'),
   ('ꜰ', 'f'),
   ('ɢ', 'g'),
   ('ʜ', 'h'),
   ('ɪ', 'i'),
   ('ᴊ', 'j'),
   ('ᴋ', 'k'),
   ('ʟ', 'l'),
   ('ᴍ', 'm'),
   ('ɴ', 'n'),
   ('ᴏ', 'o'),
   ('ᴘ', 'p'),
   ('ǫ', 'q'),
   ('ʀ', 'r'),
   ('ꜱ', 's'),
   ('ᴛ', 't'),
   ('ᴜ', 'u'),
   ('ᴠ', 'v'),
   ('ᴡ', 'w'),
   ('ʏ', 'y'),
   ('ᴢ', 'z'),
];

/// Letterlike symbols that stand in for the gaps in Unicode's maths alphabets.
const LETTERLIKE: &[(char, char)] = &[
   ('ℎ', 'h'),
   ('ℬ', 'B'),
   ('ℰ', 'E'),
   ('ℱ', 'F'),
   ('ℋ', 'H'),
   ('ℐ', 'I'),
   ('ℒ', 'L'),
   ('ℳ', 'M'),
   ('ℛ', 'R'),
   ('ℯ', 'e'),
   ('ℊ', 'g'),
   ('ℴ', 'o'),
   ('ℂ', 'C'),
   ('ℍ', 'H'),
   ('ℕ', 'N'),
   ('ℙ', 'P'),
   ('ℚ', 'Q'),
   ('ℝ', 'R'),
   ('ℤ', 'Z'),
   ('ℭ', 'C'),
   ('ℌ', 'H'),
   ('ℑ', 'I'),
   ('ℜ', 'R'),
   ('ℨ', 'Z'),
];

fn letter(offset: u32) -> char {
   let at = offset % 52;
   let base = if at < 26 { b'A' } else { b'a' };
   char::from(base + (at % 26) as u8)
}

/// The plain letter or digit a fancy one stands for, as Unicode's compatibility folding gives.
#[must_use]
pub fn plain(c: char) -> Option<char> {
   let code = u32::from(c);
   let ascii = |value: u32| char::from_u32(value);
   match code {
      // Fullwidth forms.
      0xFF01..=0xFF5E => ascii(code - 0xFF01 + 0x21),
      0x3000 => Some(' '),
      // Bold, italic, script, fraktur, double-struck, sans-serif and monospace letters.
      0x1D400..=0x1D6A3 => Some(letter(code - 0x1D400)),
      // Their digits.
      0x1D7CE..=0x1D7FF => ascii(u32::from(b'0') + (code - 0x1D7CE) % 10),
      // Circled and parenthesised letters, and squared capitals.
      0x24B6..=0x24CF => ascii(code - 0x24B6 + u32::from(b'A')),
      0x24D0..=0x24E9 => ascii(code - 0x24D0 + u32::from(b'a')),
      0x249C..=0x24B5 => ascii(code - 0x249C + u32::from(b'a')),
      0x1F130..=0x1F149 => ascii(code - 0x1F130 + u32::from(b'A')),
      // Circled digits one to nine.
      0x2460..=0x2468 => ascii(code - 0x2460 + u32::from(b'1')),
      _ => LETTERLIKE.iter().find(|(fancy, _)| *fancy == c).map(|(_, plain)| *plain),
   }
}

/// Whether `c` draws as an emoji picture, close to Unicode's `Extended_Pictographic`.
#[must_use]
pub fn pictographic(c: char) -> bool {
   matches!(
      u32::from(c),
      0x00A9
         | 0x00AE
         | 0x203C
         | 0x2049
         | 0x2122
         | 0x2139
         | 0x2194..=0x2199
         | 0x21A9..=0x21AA
         | 0x231A..=0x231B
         | 0x2328
         | 0x23CF
         | 0x23E9..=0x23F3
         | 0x23F8..=0x23FA
         | 0x24C2
         | 0x25AA..=0x25AB
         | 0x25B6
         | 0x25C0
         | 0x25FB..=0x25FE
         | 0x2600..=0x27BF
         | 0x2934..=0x2935
         | 0x2B05..=0x2B07
         | 0x2B1B..=0x2B1C
         | 0x2B50
         | 0x2B55
         | 0x3030
         | 0x303D
         | 0x3297
         | 0x3299
         | 0x1F000..=0x1F0FF
         | 0x1F10D..=0x1F10F
         | 0x1F12F
         | 0x1F16C..=0x1F171
         | 0x1F17E..=0x1F17F
         | 0x1F18E
         | 0x1F191..=0x1F19A
         | 0x1F1AD..=0x1F1E5
         | 0x1F201..=0x1F20F
         | 0x1F21A
         | 0x1F22F
         | 0x1F232..=0x1F23A
         | 0x1F23C..=0x1F23F
         | 0x1F249..=0x1F3FA
         | 0x1F400..=0x1F53D
         | 0x1F546..=0x1F64F
         | 0x1F680..=0x1F6FF
         | 0x1F774..=0x1F77F
         | 0x1F7D5..=0x1F7FF
         | 0x1F80C..=0x1F80F
         | 0x1F848..=0x1F84F
         | 0x1F85A..=0x1F85F
         | 0x1F888..=0x1F88F
         | 0x1F8AE..=0x1F8FF
         | 0x1F90C..=0x1F93A
         | 0x1F93C..=0x1F945
         | 0x1F947..=0x1FAFF
         | 0x1FC00..=0x1FFFD
   )
}

/// `name` without its decoration: fancy letters made plain, emojis gone, symbols turned into the
/// separator (a space for voice channels, stages and categories, else `-`), and no separator
/// doubled or at either end. The name as it was when nothing would be left.
#[must_use]
pub fn clean(name: &str, kind: u64, steps: Steps) -> String {
   let separator = if spaced(kind) { ' ' } else { '-' };
   let mut chars: Vec<char> = name
      .chars()
      .map(|c| {
         let c = if steps.fonts { plain(c).unwrap_or(c) } else { c };
         if steps.small_caps {
            SMALL_CAPS.iter().find(|(small, _)| *small == c).map_or(c, |(_, plain)| *plain)
         } else {
            c
         }
      })
      .collect();
   if steps.emoji {
      let mut gone = vec![false; chars.len()];
      for at in 0..chars.len() {
         if !pictographic(chars[at]) {
            continue;
         }
         gone[at] = true;
         if at > 0 && !chars[at - 1].is_ascii() {
            gone[at - 1] = true;
         }
         if at + 1 < chars.len() && !chars[at + 1].is_ascii() {
            gone[at + 1] = true;
         }
      }
      chars = chars.into_iter().zip(gone).filter(|(_, gone)| !gone).map(|(c, _)| c).collect();
   }
   if steps.symbols {
      for c in &mut chars {
         if *c == '|' || (!c.is_ascii() && !c.is_alphabetic() && !is_mark(*c)) {
            *c = separator;
         }
      }
   }
   let mut out = String::new();
   for c in chars {
      let is_gap = c == '-' || (c == ' ' && separator == ' ');
      if is_gap && out.ends_with(['-', ' ']) {
         // A run of separators keeps one; a hyphen beats a space in a text channel.
         if c == '-' && out.ends_with(' ') {
            out.pop();
            out.push('-');
         }
         continue;
      }
      out.push(c);
   }
   let trimmed = out.trim_matches(|c| c == '-' || c == ' ');
   if trimmed.is_empty() { name.to_owned() } else { trimmed.to_owned() }
}

/// Combining marks and joiners that belong to the letter before them.
fn is_mark(c: char) -> bool {
   matches!(u32::from(c), 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Channel ids from a comma or space separated list.
#[must_use]
pub fn ids(list: &str) -> Vec<u64> {
   list.split([',', ' ', '\n']).filter_map(|id| id.trim().parse().ok()).collect()
}

/// `list` with `id` added, or taken out when it was there.
#[must_use]
pub fn toggle(list: &str, id: u64) -> String {
   let mut all = ids(list);
   if let Some(at) = all.iter().position(|kept| *kept == id) {
      all.remove(at);
   } else {
      all.push(id);
   }
   all.iter().map(u64::to_string).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
   use super::*;

   fn tidy(name: &str) -> String {
      clean(name, 0, Steps::default())
   }

   #[test]
   fn emoji_and_bars_go() {
      assert_eq!(tidy("💬│general"), "general");
      assert_eq!(tidy("📢-announcements"), "announcements");
      assert_eq!(tidy("rules-📜"), "rules");
      assert_eq!(tidy("👨‍👩‍👧family"), "family");
      assert_eq!(tidy("a|b"), "a-b");
      assert_eq!(tidy("・memes・"), "memes");
   }

   #[test]
   fn fancy_letters_become_plain() {
      assert_eq!(tidy("ᴄʜᴀᴛ"), "chat");
      assert_eq!(tidy("𝐠𝐞𝐧𝐞𝐫𝐚𝐥"), "general");
      assert_eq!(tidy("ｇｅｎｅｒａｌ"), "general");
      assert_eq!(tidy("ⓜⓔⓜⓔⓢ"), "memes");
      assert_eq!(tidy("𝕔𝕙𝕒𝕥𝟙"), "chat1");
      assert_eq!(tidy("ℎ𝑒𝑙𝑙𝑜"), "hello");
   }

   #[test]
   fn letters_of_other_scripts_stay() {
      assert_eq!(tidy("общий"), "общий");
      assert_eq!(tidy("café"), "café");
      assert_eq!(tidy("日本語"), "日本語");
   }

   #[test]
   fn voice_and_categories_use_spaces() {
      assert_eq!(clean("🔊 Lounge │ One", 2, Steps::default()), "Lounge One");
      assert_eq!(clean("━━ TEXT ━━", 4, Steps::default()), "TEXT");
   }

   #[test]
   fn nothing_left_keeps_the_name() {
      assert_eq!(tidy("🔥🔥"), "🔥🔥");
      assert_eq!(tidy("general"), "general");
   }

   #[test]
   fn steps_can_be_turned_off() {
      let keep_emoji = Steps {
         emoji: false,
         symbols: false,
         ..Steps::default()
      };
      assert_eq!(clean("💬general", 0, keep_emoji), "💬general");
      let keep_caps = Steps {
         small_caps: false,
         ..Steps::default()
      };
      assert_eq!(clean("ᴄʜᴀᴛ", 0, keep_caps), "ᴄʜᴀᴛ");
   }

   #[test]
   fn ignore_list() {
      assert_eq!(ids("1, 2,x,3"), [1, 2, 3]);
      assert_eq!(toggle("1,2", 2), "1");
      assert_eq!(toggle("1", 5), "1,5");
      assert_eq!(toggle("", 5), "5");
   }
}
