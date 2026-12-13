//! Disable Compression's logic: the files' names and types, the message body, and the limits.

/// The fewest and most files one `/sendraw <count>` takes, one subcommand each. Discord takes
/// at most 10 files in one message.
pub const FEWEST: u32 = 1;
pub const MOST: u32 = 10;

/// What Discord puts before a file's name to hide it behind a spoiler.
const SPOILER: &str = "SPOILER_";

/// The number of files subcommand `path` takes, or `None` for the others.
#[must_use]
pub fn count(path: &[String]) -> Option<u32> {
   let count: u32 = path.first()?.parse().ok()?;
   (FEWEST..=MOST).contains(&count).then_some(count)
}

/// `name` with what would break a file name or a form header swapped for `_`, at most 100
/// characters, `file` when nothing is left.
#[must_use]
pub fn safe_name(name: &str) -> String {
   let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
   let cleaned: String = last
      .trim()
      .chars()
      .map(|letter| {
         if letter.is_control() || matches!(letter, '"' | ':' | '*' | '?' | '<' | '>' | '|') {
            '_'
         } else {
            letter
         }
      })
      .take(100)
      .collect();
   let cleaned = cleaned.trim().trim_matches('.').to_owned();
   if cleaned.is_empty() { "file".to_owned() } else { cleaned }
}

/// The name a file is sent under: [`safe_name`], marked as a spoiler when `spoiler` is on and
/// it isn't already.
#[must_use]
pub fn sent_name(name: &str, spoiler: bool) -> String {
   let safe = safe_name(name);
   if spoiler && !safe.starts_with(SPOILER) { format!("{SPOILER}{safe}") } else { safe }
}

/// A form header's content type for a file Sunbird read as `given`: the part before any `;`,
/// or a plain byte stream when that is empty or would break the header.
#[must_use]
pub fn content_type(given: &str) -> String {
   let main = given.split(';').next().unwrap_or_default().trim();
   let breaks = |letter: char| letter.is_control() || matches!(letter, ' ' | '"');
   if main.is_empty() || main.chars().any(breaks) {
      "application/octet-stream".to_owned()
   } else {
      main.to_owned()
   }
}

/// `text` as a JSON string, quotes included.
#[must_use]
pub fn quoted(text: &str) -> String {
   let mut out = String::with_capacity(text.len() + 2);
   out.push('"');
   for letter in text.chars() {
      match letter {
         '"' => out.push_str("\\\""),
         '\\' => out.push_str("\\\\"),
         '\n' => out.push_str("\\n"),
         '\r' => out.push_str("\\r"),
         '\t' => out.push_str("\\t"),
         letter if (letter as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", letter as u32)),
         letter => out.push(letter),
      }
   }
   out.push('"');
   out
}

/// The `payload_json` of a message with `text` and one attachment per name in `filenames`,
/// numbered as `send-multipart` numbers the files.
#[must_use]
pub fn payload(text: &str, filenames: &[String]) -> String {
   let attachments: Vec<String> = filenames
      .iter()
      .enumerate()
      .map(|(id, name)| format!("{{\"id\":{id},\"filename\":{}}}", quoted(name)))
      .collect();
   format!(
      "{{\"content\":{},\"attachments\":[{}]}}",
      quoted(text.trim()),
      attachments.join(",")
   )
}

/// The first file in `files` (name and size) over `limit` bytes.
#[must_use]
pub fn too_big(files: &[(String, usize)], limit: usize) -> Option<&(String, usize)> {
   files.iter().find(|(_, bytes)| *bytes > limit)
}

/// `bytes` as a size people read.
#[must_use]
pub fn size(bytes: usize) -> String {
   if bytes >= 1 << 20 {
      #[expect(clippy::cast_precision_loss, reason = "shown to one decimal")]
      let megabytes = bytes as f64 / f64::from(1u32 << 20);
      format!("{megabytes:.1} MB")
   } else {
      format!("{} KB", bytes.div_ceil(1024))
   }
}

/// The question asked before the files are sent.
#[must_use]
pub fn question(names: &[String], bytes: usize) -> String {
   match names {
      [only] => format!("Send {only} ({}) here as it is?", size(bytes)),
      _ => format!("Send {} files ({}) here as they are?", names.len(), size(bytes)),
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn reads_counts() {
      assert_eq!(count(&["3".to_owned()]), Some(3));
      assert_eq!(count(&["1".to_owned()]), Some(1));
      assert_eq!(count(&["10".to_owned()]), Some(10));
      assert_eq!(count(&["11".to_owned()]), None);
      assert_eq!(count(&["0".to_owned()]), None);
      assert_eq!(count(&["pick".to_owned()]), None);
      assert_eq!(count(&[]), None);
   }

   #[test]
   fn names_files() {
      assert_eq!(safe_name("C:\\Users\\x\\a\"b?.png"), "a_b_.png");
      assert_eq!(safe_name("../../.."), "file");
      assert_eq!(safe_name("  "), "file");
      assert_eq!(safe_name(&"a".repeat(150)).len(), 100);
      assert_eq!(sent_name("/home/me/cat.png", false), "cat.png");
      assert_eq!(sent_name("cat.png", true), "SPOILER_cat.png");
      assert_eq!(sent_name("SPOILER_cat.png", true), "SPOILER_cat.png");
   }

   #[test]
   fn cleans_content_types() {
      assert_eq!(content_type("image/png"), "image/png");
      assert_eq!(content_type("text/plain; charset=utf-8"), "text/plain");
      assert_eq!(content_type(""), "application/octet-stream");
      assert_eq!(content_type("a b"), "application/octet-stream");
      assert_eq!(content_type("a\"b"), "application/octet-stream");
   }

   #[test]
   fn builds_bodies() {
      assert_eq!(
         payload(" see \"this\"\n", &["a.png".to_owned()]),
         r#"{"content":"see \"this\"","attachments":[{"id":0,"filename":"a.png"}]}"#
      );
      assert_eq!(
         payload("", &["a.png".to_owned(), "b.mp4".to_owned()]),
         r#"{"content":"","attachments":[{"id":0,"filename":"a.png"},{"id":1,"filename":"b.mp4"}]}"#
      );
      assert_eq!(quoted("tab\there\u{1}"), r#""tab\there\u0001""#);
   }

   #[test]
   fn finds_files_over_the_limit() {
      let files = vec![("a.png".to_owned(), 10), ("b.png".to_owned(), 11), ("c".to_owned(), 99)];
      assert_eq!(too_big(&files, 10), Some(&("b.png".to_owned(), 11)));
      assert_eq!(too_big(&files, 99), None);
      assert_eq!(too_big(&[], 0), None);
   }

   #[test]
   fn asks_plainly() {
      assert_eq!(question(&["a.png".to_owned()], 2000), "Send a.png (2 KB) here as it is?");
      assert_eq!(
         question(&["a".to_owned(), "b".to_owned()], 3 << 20),
         "Send 2 files (3.0 MB) here as they are?"
      );
      assert_eq!(size(0), "0 KB");
      assert_eq!(size(1025), "2 KB");
   }
}
