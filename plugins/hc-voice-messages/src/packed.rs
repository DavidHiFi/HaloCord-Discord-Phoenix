//! The length and rough loudness of Ogg (Opus or Vorbis) and MP3 files, read from their packets
//! without decoding the sound. An Ogg's loudness is each packet's size, since louder or busier
//! sound takes more bytes. An MP3 states the volume of every frame.

/// A packed file's length, and one loudness value per packet or frame, in order.
#[derive(Debug, PartialEq)]
pub struct Packed {
   pub duration_secs: f64,
   pub levels:        Vec<f64>,
}

const CUT: &str = "it is cut short or damaged";

/// Whether the bytes begin like an Ogg file.
#[must_use]
pub fn is_ogg(bytes: &[u8]) -> bool {
   bytes.starts_with(b"OggS")
}

/// Whether the bytes begin like an MP3 file, with or without a tag in front.
#[must_use]
pub fn is_mp3(bytes: &[u8]) -> bool {
   bytes.starts_with(b"ID3") || Frame::read(bytes).is_some()
}

/// The packets of an Ogg file's first stream, and its last position.
fn ogg_packets(bytes: &[u8]) -> (Vec<Vec<u8>>, u64) {
   let mut packets = Vec::new();
   let mut open = Vec::new();
   let mut last = 0;
   let mut serial = None;
   let mut at = 0;
   while let Some(page) = bytes.get(at..).filter(|page| page.len() >= 27 && is_ogg(page)) {
      let count = usize::from(page[26]);
      let Some(sizes) = page.get(27..27 + count) else { break };
      let body = 27 + count;
      let end = body + sizes.iter().copied().map(usize::from).sum::<usize>();
      if page.len() < end {
         break;
      }
      at += end;
      if *serial.get_or_insert(&page[14..18]) != &page[14..18] {
         continue;
      }
      let position = u64::from_le_bytes(page[6..14].try_into().unwrap_or_default());
      // All ones means no packet ends on this page.
      if position != u64::MAX {
         last = position;
      }
      let mut from = body;
      for &size in sizes {
         let to = from + usize::from(size);
         open.extend_from_slice(&page[from..to]);
         from = to;
         if size < 255 {
            packets.push(std::mem::take(&mut open));
         }
      }
   }
   (packets, last)
}

/// How many 48 kHz samples an Opus packet holds, from its first one or two bytes.
fn opus_samples(packet: &[u8]) -> u32 {
   let Some(&first) = packet.first() else { return 0 };
   let config = first >> 3;
   let frame = match config {
      0..=11 => [480, 960, 1920, 2880][usize::from(config & 3)],
      12..=15 => [480, 960][usize::from(config & 1)],
      _ => [120, 240, 480, 960][usize::from(config & 3)],
   };
   frame
      * match first & 3 {
         0 => 1,
         3 => u32::from(packet.get(1).copied().unwrap_or(0) & 63),
         _ => 2,
      }
}

/// Reads an Ogg file holding Opus or Vorbis sound.
///
/// # Errors
/// Why it can't be read.
pub fn ogg(bytes: &[u8]) -> Result<Packed, &'static str> {
   let (packets, last) = ogg_packets(bytes);
   let head = packets.first().ok_or(CUT)?;
   let (sound, duration_secs) = if head.starts_with(b"OpusHead") && head.len() >= 12 {
      let skip = f64::from(u16::from_le_bytes([head[10], head[11]]));
      let sound = packets.get(2..).unwrap_or_default();
      let samples: f64 = sound.iter().map(|packet| f64::from(opus_samples(packet))).sum();
      (sound, (samples - skip).max(0.0) / 48_000.0)
   } else if head.starts_with(b"\x01vorbis") && head.len() >= 16 {
      let rate = u32::from_le_bytes([head[12], head[13], head[14], head[15]]);
      if rate == 0 {
         return Err(CUT);
      }
      #[expect(clippy::cast_precision_loss, reason = "a length in seconds")]
      let samples = last as f64;
      (packets.get(3..).unwrap_or_default(), samples / f64::from(rate))
   } else {
      return Err("it holds something other than Opus or Vorbis sound");
   };
   #[expect(clippy::cast_precision_loss, reason = "a packet's size")]
   let levels = sound.iter().map(|packet| packet.len() as f64).collect();
   Ok(Packed { duration_secs, levels })
}

/// One MP3 frame's header.
struct Frame {
   /// MPEG 1, whose frames hold two granules; MPEG 2 and 2.5 hold one.
   first:   bool,
   mono:    bool,
   checked: bool,
   rate:    u32,
   size:    usize,
}

impl Frame {
   /// The layer III frame header `bytes` begin with.
   fn read(bytes: &[u8]) -> Option<Self> {
      const FIRST: [u32; 14] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
      const LATER: [u32; 14] = [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
      let &[sync, kind, speed, mode, ..] = bytes else { return None };
      if sync != 0xFF || kind & 0xE0 != 0xE0 || kind & 0x06 != 0x02 {
         return None;
      }
      let version = kind >> 3 & 3;
      let first = version == 3;
      let index = usize::from(speed >> 4).checked_sub(1)?;
      let bits = *(if first { FIRST } else { LATER }).get(index)? * 1000;
      let full = *[44_100, 48_000, 32_000].get(usize::from(speed >> 2 & 3))?;
      let rate = match version {
         3 => full,
         2 => full / 2,
         0 => full / 4,
         _ => return None,
      };
      let size = if first { 144 } else { 72 } * bits / rate + u32::from(speed >> 1 & 1);
      Some(Self {
         first,
         mono: mode >> 6 == 3,
         checked: kind & 1 == 0,
         rate,
         size: size as usize,
      })
   }

   /// The frame's loudest stated volume. Its square root, since the stated volume swings wider
   /// than the sound itself.
   fn level(&self, frame: &[u8]) -> f64 {
      let start = if self.checked { 6 } else { 4 };
      let side = frame.get(start..).unwrap_or_default();
      let channels = if self.mono { 1 } else { 2 };
      let (skip, parts, width) = match (self.first, self.mono) {
         (true, true) => (18, 2, 59),
         (true, false) => (20, 4, 59),
         (false, true) => (9, channels, 63),
         (false, false) => (10, channels, 63),
      };
      (0..parts)
         .map(|part| {
            let at = skip + part * width;
            // A part with no data is silent whatever volume it states.
            if bits(side, at, 12) == 0 {
               0.0
            } else {
               2.0_f64.powf((f64::from(bits(side, at + 21, 8)) - 210.0) / 8.0)
            }
         })
         .fold(0.0, f64::max)
   }
}

/// `count` bits of `bytes` from bit `at`, 0 past the end.
fn bits(bytes: &[u8], at: usize, count: usize) -> u32 {
   (at..at + count).fold(0, |all, bit| {
      let byte = bytes.get(bit / 8).copied().unwrap_or(0);
      all << 1 | u32::from(byte >> (7 - bit % 8) & 1)
   })
}

/// Reads an MP3 file.
///
/// # Errors
/// Why it can't be read.
pub fn mp3(bytes: &[u8]) -> Result<Packed, &'static str> {
   let mut at = 0;
   if bytes.starts_with(b"ID3") {
      let size = bytes.get(6..10).ok_or(CUT)?;
      at = 10 + size.iter().fold(0, |all, &byte| all << 7 | usize::from(byte & 127));
   }
   let mut duration_secs = 0.0;
   let mut levels = Vec::new();
   while at + 4 <= bytes.len() {
      let Some(frame) = Frame::read(&bytes[at..]) else {
         at += 1;
         continue;
      };
      let end = at + frame.size;
      // Stray bytes can look like a header, so another one has to follow unless the file ends.
      if end + 4 <= bytes.len() && Frame::read(&bytes[end..]).is_none() && !bytes[end..].starts_with(b"TAG") {
         at += 1;
         continue;
      }
      let whole = &bytes[at..end.min(bytes.len())];
      at = end;
      // An encoder's first frame can be notes about the file, with no sound.
      let notes = &whole[..whole.len().min(48)];
      let noted = levels.is_empty()
         && notes.windows(4).any(|word| matches!(word, b"Xing" | b"Info" | b"VBRI"));
      if noted {
         continue;
      }
      duration_secs += if frame.first { 1152.0 } else { 576.0 } / f64::from(frame.rate);
      levels.push(frame.level(whole));
   }
   if levels.is_empty() {
      return Err("no MP3 sound was found in it");
   }
   Ok(Packed { duration_secs, levels })
}

#[cfg(test)]
mod tests {
   use super::*;

   /// An Ogg page of stream `serial` ending at `position`, holding whole `packets`.
   fn page(serial: u32, position: u64, packets: &[&[u8]]) -> Vec<u8> {
      let mut sizes = Vec::new();
      for packet in packets {
         sizes.extend(vec![255; packet.len() / 255]);
         sizes.push((packet.len() % 255) as u8);
      }
      let mut out = b"OggS\0\0".to_vec();
      out.extend(position.to_le_bytes());
      out.extend(serial.to_le_bytes());
      out.extend([0; 8]);
      out.push(sizes.len() as u8);
      out.extend(sizes);
      out.extend(packets.concat());
      out
   }

   fn opus(sound: &[&[u8]]) -> Vec<u8> {
      let mut head = b"OpusHead\x01\x01".to_vec();
      head.extend(960u16.to_le_bytes());
      head.extend([0; 7]);
      [page(1, 0, &[&head]), page(1, 0, &[b"OpusTags"]), page(1, 999, sound)].concat()
   }

   /// A packet of one 20 ms frame, `size` bytes long.
   fn packet(size: usize) -> Vec<u8> {
      let mut out = vec![1 << 3; size];
      out[1..].fill(0);
      out
   }

   #[test]
   fn reads_opus() {
      let (quiet, loud) = (packet(20), packet(600));
      let file = opus(&[&quiet, &loud, &quiet]);
      let read = ogg(&file).unwrap();
      // Three 20 ms packets, less the 20 ms the header says to skip.
      assert!((read.duration_secs - 0.04).abs() < 1e-9);
      assert_eq!(read.levels, vec![20.0, 600.0, 20.0]);
   }

   #[test]
   fn counts_opus_samples() {
      assert_eq!(opus_samples(&[]), 0);
      assert_eq!(opus_samples(&[3 << 3]), 2880);
      assert_eq!(opus_samples(&[13 << 3 | 1]), 1920);
      assert_eq!(opus_samples(&[16 << 3 | 3, 4]), 480);
   }

   #[test]
   fn reads_vorbis() {
      let mut head = b"\x01vorbis\0\0\0\0\x01".to_vec();
      head.extend(44_100u32.to_le_bytes());
      let file = [
         page(1, 0, &[&head]),
         page(1, 0, &[b"\x03vorbis", b"\x05vorbis"]),
         page(2, 7, &[b"another stream"]),
         page(1, 88_200, &[&[0; 30], &[0; 60]]),
      ]
      .concat();
      let read = ogg(&file).unwrap();
      assert!((read.duration_secs - 2.0).abs() < 1e-9);
      assert_eq!(read.levels, vec![30.0, 60.0]);
   }

   #[test]
   fn refuses_other_oggs() {
      assert!(ogg(&page(1, 0, &[b"fLaC"])).is_err());
      assert!(ogg(b"OggS\0\x02cut").is_err());
   }

   /// A mono 44.1 kHz 128 kbit frame stating volume `gain`.
   fn frame(gain: u8) -> Vec<u8> {
      let mut out = vec![0; 417];
      out[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0xC0]);
      for part in 0..2 {
         let at = 32 + 18 + part * 59;
         let mut set = |bit: usize| out[bit / 8] |= 1 << (7 - bit % 8);
         set(at + 11);
         for bit in (0..8).filter(|bit| gain >> (7 - bit) & 1 == 1) {
            set(at + 21 + bit);
         }
      }
      out
   }

   #[test]
   fn reads_mp3() {
      let mut notes = frame(0);
      notes[21..25].copy_from_slice(b"Info");
      let mut file = b"ID3\x04\0\0\0\0\0\x03abc".to_vec();
      file.extend([notes, frame(210), frame(202), frame(210)].concat());
      let read = mp3(&file).unwrap();
      assert!((read.duration_secs - 3.0 * 1152.0 / 44_100.0).abs() < 1e-9);
      assert_eq!(read.levels, vec![1.0, 0.5, 1.0]);
   }

   #[test]
   fn tells_files_apart() {
      assert!(is_mp3(&frame(1)));
      assert!(!is_mp3(b"\xFF\xF1\x50\x80 an aac"));
      assert!(!is_mp3(b"RIFF"));
      assert!(mp3(b"ID3").is_err());
      assert!(mp3(b"ID3\x04\0\0\0\0\0\0nothing").is_err());
   }

   #[test]
   fn survives_every_cut() {
      let sound = packet(300);
      for file in [opus(&[&sound, &sound]), [frame(200), frame(200)].concat()] {
         for end in 0..file.len() {
            let _ = ogg(&file[..end]);
            let _ = mp3(&file[..end]);
         }
      }
   }
}
