//! Guild Picker Dumper's logic: which file each emoji and sticker becomes, and the zip of them.

/// What a download takes from the server.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
   Emojis,
   Stickers,
   Both,
}

impl Kind {
   /// The word a zip's name and a toast use.
   #[must_use]
   pub const fn word(self) -> &'static str {
      match self {
         Self::Emojis => "emojis",
         Self::Stickers => "stickers",
         Self::Both => "emojis and stickers",
      }
   }

   /// The menu's submenu row for `child`, in the order the rows are added.
   #[must_use]
   pub const fn from_child(child: u32) -> Option<Self> {
      match child {
         0 => Some(Self::Emojis),
         1 => Some(Self::Stickers),
         2 => Some(Self::Both),
         _ => None,
      }
   }
}

/// One file to fetch and the name it gets in the zip.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Asset {
   pub url:      String,
   /// A second address tried when the first fails, as an animated sticker may only be a GIF.
   pub fallback: Option<(String, String)>,
   pub name:     String,
}

/// `name` with what Windows refuses in a file name swapped for `_`, never empty.
#[must_use]
pub fn safe_name(name: &str) -> String {
   let cleaned: String = name
      .chars()
      .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
      .collect();
   let trimmed = cleaned.trim().trim_end_matches('.').trim();
   if trimmed.is_empty() { "unnamed".to_owned() } else { trimmed.chars().take(100).collect() }
}

/// The nearest size Discord's picture server makes, from 16 to 4096.
#[must_use]
pub fn picture_size(wanted: f64) -> u32 {
   if !wanted.is_finite() {
      return 512;
   }
   let clamped = wanted.clamp(16.0, 4096.0);
   let mut size = 16u32;
   while size < 4096 && f64::from(size * 2) <= clamped * 1.5 {
      size *= 2;
   }
   size
}

/// The file for emoji `id` called `name`. An animated one stays a GIF unless `still`.
#[must_use]
pub fn emoji(id: u64, name: &str, animated: bool, still: bool, size: u32) -> Asset {
   let ext = if animated && !still { "gif" } else { "png" };
   Asset {
      url:      format!("https://cdn.discordapp.com/emojis/{id}.{ext}?size={size}&quality=lossless"),
      fallback: None,
      name:     format!("{}_{id}.{ext}", safe_name(name)),
   }
}

/// The file for sticker `id` of Discord's `format` (1 PNG, 2 APNG, 3 Lottie, 4 GIF). `None`
/// for a Lottie sticker when `lottie` is off, or a format Discord has not made yet.
#[must_use]
pub fn sticker(id: u64, name: &str, format: u64, lottie: bool) -> Option<Asset> {
   let safe = safe_name(name);
   let (url, ext, fallback) = match format {
      1 => (format!("https://media.discordapp.net/stickers/{id}.png?size=4096&passthrough=false"), "png", None),
      2 => (
         format!("https://media.discordapp.net/stickers/{id}.png?size=4096&passthrough=true"),
         "png",
         Some((
            format!("https://media.discordapp.net/stickers/{id}.gif?size=4096&passthrough=true"),
            format!("{safe}_{id}.gif"),
         )),
      ),
      3 if lottie => (format!("https://cdn.discordapp.com/stickers/{id}.json"), "json", None),
      4 => (format!("https://media.discordapp.net/stickers/{id}.gif?size=4096&passthrough=true"), "gif", None),
      _ => return None,
   };
   Some(Asset {
      url,
      fallback,
      name: format!("{safe}_{id}.{ext}"),
   })
}

/// Whether a fetched body is a picture or sticker file, not an error page.
#[must_use]
pub fn looks_like_file(status: u16, content_type: Option<&str>, body: &[u8]) -> bool {
   (200..300).contains(&status)
      && !body.is_empty()
      && !content_type.is_some_and(|kind| kind.starts_with("text/"))
}

/// The suggested name of the zip of `kind` from server `guild`.
#[must_use]
pub fn zip_name(guild: &str, kind: Kind) -> String {
   let what = match kind {
      Kind::Emojis => "emojis",
      Kind::Stickers => "stickers",
      Kind::Both => "emojis-and-stickers",
   };
   format!("{}-{what}.zip", safe_name(guild))
}

/// The toast once a zip is saved.
#[must_use]
pub fn summary(kind: Kind, saved: usize, failed: usize) -> String {
   let plural = if saved == 1 { "file" } else { "files" };
   if failed == 0 {
      format!("Saved {saved} {plural} of {}", kind.word())
   } else {
      format!("Saved {saved} {plural} of {}; {failed} could not be downloaded", kind.word())
   }
}

/// Every name in `names` made distinct, keeping the first as it is and numbering the rest.
#[must_use]
pub fn distinct(names: &[String]) -> Vec<String> {
   let mut seen = std::collections::HashSet::new();
   names
      .iter()
      .map(|name| {
         if seen.insert(name.to_lowercase()) {
            return name.clone();
         }
         let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
         let mut at = 2;
         loop {
            let next = if ext.is_empty() { format!("{stem} ({at})") } else { format!("{stem} ({at}).{ext}") };
            if seen.insert(next.to_lowercase()) {
               return next;
            }
            at += 1;
         }
      })
      .collect()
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

   #[test]
   fn names_are_safe() {
      assert_eq!(safe_name("a/b:c?"), "a_b_c_");
      assert_eq!(safe_name("  ...  "), "unnamed");
      assert_eq!(safe_name("ok."), "ok");
      assert_eq!(safe_name(""), "unnamed");
   }

   #[test]
   fn sizes_snap_to_discord() {
      assert_eq!(picture_size(512.0), 512);
      assert_eq!(picture_size(1.0), 16);
      assert_eq!(picture_size(9000.0), 4096);
      assert_eq!(picture_size(f64::NAN), 512);
      assert_eq!(picture_size(100.0), 128);
      assert_eq!(picture_size(60.0), 64);
   }

   #[test]
   fn emoji_files() {
      let gif = emoji(5, "party", true, false, 512);
      assert_eq!(gif.name, "party_5.gif");
      assert!(gif.url.contains("/emojis/5.gif?size=512"));
      assert_eq!(emoji(5, "party", true, true, 64).name, "party_5.png");
      assert_eq!(emoji(6, "x", false, false, 64).name, "x_6.png");
   }

   #[test]
   fn sticker_files() {
      assert_eq!(sticker(9, "wave", 1, true).unwrap().name, "wave_9.png");
      let apng = sticker(9, "wave", 2, true).unwrap();
      assert_eq!(apng.fallback.unwrap().1, "wave_9.gif");
      assert_eq!(sticker(9, "wave", 3, true).unwrap().name, "wave_9.json");
      assert!(sticker(9, "wave", 3, false).is_none());
      assert_eq!(sticker(9, "wave", 4, true).unwrap().name, "wave_9.gif");
      assert!(sticker(9, "wave", 7, true).is_none());
   }

   #[test]
   fn bodies_are_checked() {
      assert!(looks_like_file(200, Some("image/png"), b"x"));
      assert!(!looks_like_file(404, Some("image/png"), b"x"));
      assert!(!looks_like_file(200, Some("text/html"), b"x"));
      assert!(!looks_like_file(200, None, b""));
   }

   #[test]
   fn kinds_and_words() {
      assert_eq!(Kind::from_child(2), Some(Kind::Both));
      assert_eq!(Kind::from_child(3), None);
      assert_eq!(zip_name("My: Server", Kind::Emojis), "My_ Server-emojis.zip");
      assert_eq!(summary(Kind::Stickers, 1, 0), "Saved 1 file of stickers");
      assert_eq!(summary(Kind::Emojis, 3, 2), "Saved 3 files of emojis; 2 could not be downloaded");
   }

   #[test]
   fn names_made_distinct() {
      let names = ["a.png", "A.png", "a.png", "b"].map(str::to_owned);
      assert_eq!(distinct(&names), ["a.png", "A (2).png", "a (3).png", "b"]);
   }

   #[test]
   fn zip_round_trip() {
      let body = b"hello";
      let mut crc = Crc::default();
      crc.update(body);
      assert_eq!(crc.value(), 0x3610_A686);
      let mut zip = Zip::new(dos_stamp(0));
      zip.add("a.txt", Method::Stored, crc.value(), body.len(), body).unwrap();
      let out = zip.finish().unwrap();
      assert_eq!(&out[..4], &[0x50, 0x4B, 0x03, 0x04]);
      assert_eq!(&out[out.len() - 22..out.len() - 18], &[0x50, 0x4B, 0x05, 0x06]);
   }
}
