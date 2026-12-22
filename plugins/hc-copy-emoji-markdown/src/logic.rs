//! Finds custom emoji in a message and writes them out as markdown, links or names.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emoji {
   pub name:     String,
   pub id:       u64,
   pub animated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
   Markdown,
   Link,
   Name,
}

/// Every `<:name:id>` and `<a:name:id>` in `text`, in order.
pub fn find_emojis(text: &str) -> Vec<Emoji> {
   let mut found = Vec::new();
   let mut rest = text;
   while let Some(start) = rest.find('<') {
      rest = &rest[start + 1..];
      if let Some((emoji, used)) = parse_one(rest) {
         found.push(emoji);
         rest = &rest[used..];
      }
   }
   found
}

/// Reads `a:name:id>` or `:name:id>` from the start of `text`, giving the emoji and the bytes used.
fn parse_one(text: &str) -> Option<(Emoji, usize)> {
   let (animated, body) = match text.strip_prefix("a:") {
      Some(body) => (true, body),
      None => (false, text.strip_prefix(':')?),
   };
   let name_end = body.find(':')?;
   let name = &body[..name_end];
   if !(2..=32).contains(&name.len()) || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') {
      return None;
   }
   let digits = &body[name_end + 1..];
   let id_end = digits.find('>')?;
   let id_text = &digits[..id_end];
   if !(15..=21).contains(&id_text.len()) || !id_text.bytes().all(|byte| byte.is_ascii_digit()) {
      return None;
   }
   let id = id_text.parse().ok()?;
   let used = text.len() - digits.len() + id_end + 1;
   Some((
      Emoji {
         name: name.to_owned(),
         id,
         animated,
      },
      used,
   ))
}

/// Keeps the first of each emoji id, in order.
pub fn dedupe(list: Vec<Emoji>) -> Vec<Emoji> {
   let mut seen = Vec::new();
   list
      .into_iter()
      .filter(|emoji| {
         if seen.contains(&emoji.id) {
            false
         } else {
            seen.push(emoji.id);
            true
         }
      })
      .collect()
}

pub fn markdown(emoji: &Emoji) -> String {
   let prefix = if emoji.animated { "a" } else { "" };
   format!("<{prefix}:{}:{}>", emoji.name, emoji.id)
}

/// The picture link on Discord's CDN, `size` already snapped.
pub fn link(emoji: &Emoji, size: u32) -> String {
   let kind = if emoji.animated { "gif" } else { "png" };
   format!("https://cdn.discordapp.com/emojis/{}.{kind}?size={size}&quality=lossless", emoji.id)
}

/// The nearest power of two from 16 to 4096 at or above `size`.
pub fn snap_size(size: f64) -> u32 {
   if size.is_nan() {
      return 64;
   }
   let mut snapped = 16_u32;
   while f64::from(snapped) < size && snapped < 4096 {
      snapped *= 2;
   }
   snapped
}

pub fn render(list: &[Emoji], format: Format, size: u32, separator: &str) -> Option<String> {
   if list.is_empty() {
      return None;
   }
   let parts: Vec<String> = list
      .iter()
      .map(|emoji| match format {
         Format::Markdown => markdown(emoji),
         Format::Link => link(emoji, size),
         Format::Name => format!(":{}:", emoji.name),
      })
      .collect();
   Some(parts.join(separator))
}

pub fn toast_text(count: usize) -> String {
   if count == 1 { "Emoji copied".to_owned() } else { format!("{count} emoji copied") }
}

#[cfg(test)]
mod tests {
   use super::*;

   fn emoji(name: &str, id: u64, animated: bool) -> Emoji {
      Emoji {
         name: name.to_owned(),
         id,
         animated,
      }
   }

   #[test]
   fn finds_still_and_animated() {
      let text = "hi <:wave:123456789012345678> and <a:party_blob:223456789012345678>!";
      assert_eq!(find_emojis(text), vec![
         emoji("wave", 123_456_789_012_345_678, false),
         emoji("party_blob", 223_456_789_012_345_678, true)
      ]);
   }

   #[test]
   fn skips_mentions_and_broken_tags() {
      let text = "<@123456789012345678> <#123456789012345678> <:x:123456789012345678> <:ok:12> <:ok:abc> <:ok:123456789012345678";
      assert!(find_emojis(text).is_empty());
   }

   #[test]
   fn finds_emoji_right_after_a_broken_one() {
      let text = "<<:cat:323456789012345678>";
      assert_eq!(find_emojis(text), vec![emoji("cat", 323_456_789_012_345_678, false)]);
   }

   #[test]
   fn handles_text_around_unicode() {
      let text = "héllo 👍<:cat:323456789012345678>ünd";
      assert_eq!(find_emojis(text).len(), 1);
   }

   #[test]
   fn dedupe_keeps_first() {
      let list = vec![emoji("a1", 1, false), emoji("b2", 2, false), emoji("a1", 1, false)];
      assert_eq!(dedupe(list), vec![emoji("a1", 1, false), emoji("b2", 2, false)]);
   }

   #[test]
   fn markdown_and_links() {
      assert_eq!(markdown(&emoji("cat", 5, false)), "<:cat:5>");
      assert_eq!(markdown(&emoji("cat", 5, true)), "<a:cat:5>");
      assert_eq!(link(&emoji("cat", 5, false), 48), "https://cdn.discordapp.com/emojis/5.png?size=48&quality=lossless");
      assert_eq!(link(&emoji("cat", 5, true), 64), "https://cdn.discordapp.com/emojis/5.gif?size=64&quality=lossless");
   }

   #[test]
   fn snaps_sizes() {
      assert_eq!(snap_size(0.0), 16);
      assert_eq!(snap_size(48.0), 64);
      assert_eq!(snap_size(64.0), 64);
      assert_eq!(snap_size(9000.0), 4096);
      assert_eq!(snap_size(f64::NAN), 64);
   }

   #[test]
   fn renders_each_format() {
      let list = [emoji("cat", 5, false), emoji("dog", 6, true)];
      assert_eq!(render(&list, Format::Markdown, 48, " ").as_deref(), Some("<:cat:5> <a:dog:6>"));
      assert_eq!(render(&list, Format::Name, 48, "\n").as_deref(), Some(":cat:\n:dog:"));
      assert!(render(&[], Format::Markdown, 48, " ").is_none());
   }

   #[test]
   fn toast_counts() {
      assert_eq!(toast_text(1), "Emoji copied");
      assert_eq!(toast_text(3), "3 emoji copied");
   }
}
