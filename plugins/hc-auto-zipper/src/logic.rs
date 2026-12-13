//! Auto Zipper's logic: which files get zipped, their names, and the zip file itself.

/// The fewest and most files one `/zip <count>` takes, one subcommand each.
pub const FEWEST: u32 = 1;
pub const MOST: u32 = 10;

/// File endings whose bytes are already packed, so shrinking them again only costs time.
const PACKED: &[&str] = &[
   "7z", "aac", "apk", "avif", "br", "bz2", "docx", "flac", "gif", "gz", "heic", "jar", "jpeg",
   "jpg", "m4a", "m4v", "mkv", "mov", "mp3", "mp4", "odt", "ogg", "opus", "png", "pptx", "rar",
   "webm", "webp", "xlsx", "xz", "zip", "zst",
];

/// The number of files subcommand `path` takes, or `None` for the others.
#[must_use]
pub fn count(path: &[String]) -> Option<u32> {
   let count: u32 = path.first()?.parse().ok()?;
   (FEWEST..=MOST).contains(&count).then_some(count)
}

/// The ending of `filename`, lower case and without its dot.
#[must_use]
pub fn kind(filename: &str) -> Option<String> {
   let (stem, ending) = filename.rsplit_once('.')?;
   (!stem.is_empty() && !ending.is_empty()).then(|| ending.to_lowercase())
}

/// The endings in a list like `.psd, exe,.ISO`, lower case and without dots.
#[must_use]
pub fn kinds(list: &str) -> Vec<String> {
   list
      .split([',', ' ', ';'])
      .map(|kind| kind.trim().trim_start_matches('.').to_lowercase())
      .filter(|kind| !kind.is_empty())
      .collect()
}

/// Whether `/zip auto` zips a file: its ending is on the list or it is over the upload limit.
#[must_use]
pub fn should_zip(filename: &str, size: usize, kinds: &[String], limit: usize) -> bool {
   size > limit || kind(filename).is_some_and(|kind| kinds.contains(&kind))
}

/// Whether shrinking `filename` again is worth the time.
#[must_use]
pub fn worth_shrinking(filename: &str) -> bool {
   kind(filename).is_none_or(|kind| !PACKED.contains(&kind.as_str()))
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

/// Names for the files inside one zip: safe, and no two the same (a second `a.txt` becomes
/// `a (2).txt`).
#[must_use]
pub fn entry_names(names: &[String]) -> Vec<String> {
   let mut taken: Vec<String> = Vec::new();
   let mut out = Vec::new();
   for name in names {
      let safe = safe_name(name);
      let (stem, ending) = match safe.rsplit_once('.') {
         Some((stem, ending)) if !stem.is_empty() => (stem.to_owned(), format!(".{ending}")),
         _ => (safe.clone(), String::new()),
      };
      let mut pick = safe.clone();
      let mut number = 2;
      while taken.contains(&pick.to_lowercase()) {
         pick = format!("{stem} ({number}){ending}");
         number += 1;
      }
      taken.push(pick.to_lowercase());
      out.push(pick);
   }
   out
}

/// The zip's own name: `wanted` when given, else the only file's name, else `files`; always
/// ending in `.zip`.
#[must_use]
pub fn zip_name(wanted: &str, files: &[String]) -> String {
   fn without_zip(name: &str) -> &str {
      let cut = name.len().saturating_sub(4);
      match name.get(cut..) {
         Some(ending) if ending.eq_ignore_ascii_case(".zip") => &name[..cut],
         _ => name,
      }
   }
   let wanted = without_zip(wanted.trim()).trim();
   let base = if !wanted.is_empty() {
      safe_name(wanted)
   } else if let [only] = files {
      let safe = safe_name(only);
      match safe.rsplit_once('.') {
         Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
         _ => safe,
      }
   } else {
      "files".to_owned()
   };
   let base = without_zip(&base).trim();
   format!("{}.zip", if base.is_empty() { "files" } else { base })
}

/// A form header's content type for a file Discord sent as `given`: the part before any `;`,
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

/// The `payload_json` of a message with `text` and one file named `filename`.
#[must_use]
pub fn payload(text: &str, filename: &str) -> String {
   format!(
      "{{\"content\":{},\"attachments\":[{{\"id\":0,\"filename\":{}}}]}}",
      quoted(text.trim()),
      quoted(filename)
   )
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

/// The question asked before a zip is sent.
#[must_use]
pub fn question(name: &str, files: usize, bytes: usize) -> String {
   let plural = if files == 1 { "" } else { "s" };
   format!("Send {name} ({files} file{plural}, {}) here?", size(bytes))
}

const fn crc_table() -> [u32; 256] {
   let mut table = [0u32; 256];
   let mut at = 0;
   while at < 256 {
      #[expect(clippy::cast_possible_truncation, reason = "at is below 256")]
      let mut value = at as u32;
      let mut bit = 0;
      while bit < 8 {
         value = if value & 1 == 1 { (value >> 1) ^ 0xEDB8_8320 } else { value >> 1 };
         bit += 1;
      }
      table[at] = value;
      at += 1;
   }
   table
}

static CRC_TABLE: [u32; 256] = crc_table();

/// The CRC-32 a zip keeps of each file, fed a piece at a time.
#[derive(Clone, Copy)]
pub struct Crc(u32);

impl Default for Crc {
   fn default() -> Self {
      Self(0xFFFF_FFFF)
   }
}

impl Crc {
   pub fn update(&mut self, bytes: &[u8]) {
      let mut value = self.0;
      for byte in bytes {
         value = CRC_TABLE[((value ^ u32::from(*byte)) & 0xFF) as usize] ^ (value >> 8);
      }
      self.0 = value;
   }

   /// The checksum of everything fed so far.
   #[must_use]
   pub const fn value(self) -> u32 {
      !self.0
   }
}

/// The DOS time and date a zip stamps its files with, for `ms` since the Unix epoch (UTC);
/// 1 January 1980 for anything earlier.
#[must_use]
pub fn dos_stamp(ms: u64) -> (u16, u16) {
   let seconds = ms / 1000;
   let days = seconds / 86_400;
   let of_day = seconds % 86_400;
   let (year, month, day) = civil(days);
   if year < 1980 {
      return (0, (1 << 5) | 1);
   }
   let year = (year - 1980).min(127);
   #[expect(clippy::cast_possible_truncation, reason = "each part fits its bits")]
   let time = (((of_day / 3600) << 11) | ((of_day % 3600 / 60) << 5) | (of_day % 60 / 2)) as u16;
   #[expect(clippy::cast_possible_truncation, reason = "each part fits its bits")]
   let date = ((year << 9) | (month << 5) | day) as u16;
   (time, date)
}

/// Year, month and day of `days` since 1970-01-01 (Howard Hinnant's civil-from-days).
const fn civil(days: u64) -> (u64, u64, u64) {
   let shifted = days + 719_468;
   let era = shifted / 146_097;
   let of_era = shifted - era * 146_097;
   let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
   let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
   let shifted_month = (5 * of_year + 2) / 153;
   let day = of_year - (153 * shifted_month + 2) / 5 + 1;
   let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
   let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
   (year, month, day)
}

/// How a file's bytes sit in the zip.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
   Stored,
   Deflated,
}

/// A zip file written one file at a time, without zip64: every size stays under 4 GB.
pub struct Zip {
   out:     Vec<u8>,
   central: Vec<u8>,
   count:   u16,
   stamp:   (u16, u16),
}

fn push16(out: &mut Vec<u8>, value: u16) {
   out.extend_from_slice(&value.to_le_bytes());
}

fn push32(out: &mut Vec<u8>, value: u32) {
   out.extend_from_slice(&value.to_le_bytes());
}

impl Zip {
   #[must_use]
   pub const fn new(stamp: (u16, u16)) -> Self {
      Self {
         out: Vec::new(),
         central: Vec::new(),
         count: 0,
         stamp,
      }
   }

   /// Adds a file whose bytes, packed by `method`, are `data`, `size` long before packing with
   /// checksum `crc`. `None` when it would pass zip's limits.
   pub fn add(
      &mut self,
      name: &str,
      method: Method,
      crc: u32,
      size: usize,
      data: &[u8],
   ) -> Option<()> {
      let name_length = u16::try_from(name.len()).ok()?;
      let size = u32::try_from(size).ok()?;
      let packed = u32::try_from(data.len()).ok()?;
      let offset = u32::try_from(self.out.len()).ok()?;
      let count = self.count.checked_add(1)?;
      u32::try_from(self.out.len() + 30 + name.len() + data.len()).ok()?;
      let method = match method {
         Method::Stored => 0,
         Method::Deflated => 8,
      };
      // Bit 11: the name is UTF-8.
      let flags = 1 << 11;
      let (time, date) = self.stamp;
      let out = &mut self.out;
      push32(out, 0x0403_4B50);
      for value in [20, flags, method, time, date] {
         push16(out, value);
      }
      for value in [crc, packed, size] {
         push32(out, value);
      }
      push16(out, name_length);
      push16(out, 0);
      out.extend_from_slice(name.as_bytes());
      out.extend_from_slice(data);
      let central = &mut self.central;
      push32(central, 0x0201_4B50);
      for value in [20, 20, flags, method, time, date] {
         push16(central, value);
      }
      for value in [crc, packed, size] {
         push32(central, value);
      }
      for value in [name_length, 0, 0, 0, 0] {
         push16(central, value);
      }
      push32(central, 0);
      push32(central, offset);
      central.extend_from_slice(name.as_bytes());
      self.count = count;
      Some(())
   }

   /// The finished zip's bytes, `None` when it would pass zip's limits.
   #[must_use]
   pub fn finish(self) -> Option<Vec<u8>> {
      let Self {
         mut out,
         central,
         count,
         ..
      } = self;
      let start = u32::try_from(out.len()).ok()?;
      let length = u32::try_from(central.len()).ok()?;
      u32::try_from(out.len() + central.len() + 22).ok()?;
      out.extend_from_slice(&central);
      push32(&mut out, 0x0605_4B50);
      for value in [0, 0, count, count] {
         push16(&mut out, value);
      }
      push32(&mut out, length);
      push32(&mut out, start);
      push16(&mut out, 0);
      Some(out)
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   fn crc_of(bytes: &[u8]) -> u32 {
      let mut crc = Crc::default();
      crc.update(bytes);
      crc.value()
   }

   fn read16(bytes: &[u8], at: usize) -> u16 {
      u16::from_le_bytes([bytes[at], bytes[at + 1]])
   }

   fn read32(bytes: &[u8], at: usize) -> u32 {
      u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
   }

   #[test]
   fn reads_counts() {
      assert_eq!(count(&["3".to_owned()]), Some(3));
      assert_eq!(count(&["1".to_owned()]), Some(1));
      assert_eq!(count(&["11".to_owned()]), None);
      assert_eq!(count(&["pick".to_owned()]), None);
      assert_eq!(count(&[]), None);
   }

   #[test]
   fn picks_what_to_zip() {
      let list = kinds(".psd, exe;.ISO,, blend");
      assert_eq!(list, ["psd", "exe", "iso", "blend"]);
      assert!(should_zip("Setup.EXE", 10, &list, 100));
      assert!(should_zip("notes.txt", 101, &list, 100));
      assert!(!should_zip("notes.txt", 100, &list, 100));
      assert!(!should_zip(".exe", 10, &list, 100));
      assert_eq!(kind("archive.tar.gz").as_deref(), Some("gz"));
      assert_eq!(kind("README"), None);
      assert!(worth_shrinking("notes.txt"));
      assert!(worth_shrinking("README"));
      assert!(!worth_shrinking("clip.MP4"));
   }

   #[test]
   fn names_files() {
      assert_eq!(safe_name("C:\\Users\\x\\a\"b?.txt"), "a_b_.txt");
      assert_eq!(safe_name("../../.."), "file");
      assert_eq!(safe_name("  "), "file");
      let names = ["a.txt", "A.txt", "a.txt", "b", "b"].map(str::to_owned);
      assert_eq!(entry_names(&names), ["a.txt", "A (2).txt", "a (3).txt", "b", "b (2)"]);
      assert_eq!(zip_name("", &["photo.psd".to_owned()]), "photo.zip");
      assert_eq!(zip_name("", &["a".to_owned(), "b".to_owned()]), "files.zip");
      assert_eq!(zip_name(" My Stuff.ZIP ", &[]), "My Stuff.zip");
      assert_eq!(zip_name(".zip", &[]), "files.zip");
      assert_eq!(zip_name("a/b", &[]), "b.zip");
   }

   #[test]
   fn cleans_content_types() {
      assert_eq!(content_type("image/png"), "image/png");
      assert_eq!(content_type("text/plain; charset=utf-8"), "text/plain");
      assert_eq!(content_type(""), "application/octet-stream");
      assert_eq!(content_type("a b"), "application/octet-stream");
   }

   #[test]
   fn builds_bodies() {
      assert_eq!(
         payload(" see \"this\"\n", "a.zip"),
         r#"{"content":"see \"this\"","attachments":[{"id":0,"filename":"a.zip"}]}"#
      );
      assert_eq!(question("a.zip", 1, 2000), "Send a.zip (1 file, 2 KB) here?");
      assert_eq!(question("a.zip", 3, 3 << 20), "Send a.zip (3 files, 3.0 MB) here?");
   }

   #[test]
   fn checks_sums() {
      assert_eq!(crc_of(b""), 0);
      assert_eq!(crc_of(b"123456789"), 0xCBF4_3926);
      let mut pieces = Crc::default();
      pieces.update(b"1234");
      pieces.update(b"56789");
      assert_eq!(pieces.value(), 0xCBF4_3926);
   }

   #[test]
   fn stamps_times() {
      // 2026-12-12 15:04:06 UTC.
      let (time, date) = dos_stamp(1_797_087_846_000);
      assert_eq!(time, (15 << 11) | (4 << 5) | 3);
      assert_eq!(date, (46 << 9) | (12 << 5) | 12);
      assert_eq!(dos_stamp(0), (0, (1 << 5) | 1));
      assert_eq!(civil(0), (1970, 1, 1));
      assert_eq!(civil(11_016), (2000, 2, 29));
   }

   #[test]
   fn writes_a_zip() {
      let mut zip = Zip::new((1, 2));
      zip.add("a.txt", Method::Stored, crc_of(b"hello"), 5, b"hello").unwrap();
      zip.add("b.bin", Method::Deflated, 7, 100, b"xyz").unwrap();
      let bytes = zip.finish().unwrap();
      assert_eq!(read32(&bytes, 0), 0x0403_4B50);
      assert_eq!(read16(&bytes, 6), 1 << 11);
      assert_eq!(read16(&bytes, 8), 0);
      assert_eq!(read32(&bytes, 14), crc_of(b"hello"));
      assert_eq!(read32(&bytes, 18), 5);
      assert_eq!(&bytes[30..35], b"a.txt");
      assert_eq!(&bytes[35..40], b"hello");
      let second = 40;
      assert_eq!(read32(&bytes, second), 0x0403_4B50);
      assert_eq!(read16(&bytes, second + 8), 8);
      assert_eq!(read32(&bytes, second + 18), 3);
      assert_eq!(read32(&bytes, second + 22), 100);
      let end = bytes.len() - 22;
      assert_eq!(read32(&bytes, end), 0x0605_4B50);
      assert_eq!(read16(&bytes, end + 10), 2);
      let start = read32(&bytes, end + 16) as usize;
      let length = read32(&bytes, end + 12) as usize;
      assert_eq!(start, second + 30 + 5 + 3);
      assert_eq!(start + length, end);
      assert_eq!(read32(&bytes, start), 0x0201_4B50);
      assert_eq!(read32(&bytes, start + 42), 0);
      let next = start + 46 + 5;
      assert_eq!(read32(&bytes, next), 0x0201_4B50);
      assert_eq!(read32(&bytes, next + 42), second as u32);
   }

   #[test]
   fn empty_zip_is_valid() {
      let bytes = Zip::new((0, 33)).finish().unwrap();
      assert_eq!(bytes.len(), 22);
      assert_eq!(read32(&bytes, 0), 0x0605_4B50);
   }
}
