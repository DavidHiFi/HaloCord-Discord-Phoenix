//! Voice Messages' logic: reading a sound file's length and loudness, the waveform Discord draws,
//! and the message JSON that makes it a voice message.

#[path = "packed.rs"]
mod packed;

use packed::Packed;

/// The message flag Discord uses for a voice message.
pub const VOICE_MESSAGE_FLAG: u32 = 1 << 13;

/// The most points Discord draws in a waveform.
const MAX_POINTS: usize = 256;

/// The longest voice message Discord takes, in seconds.
pub const LONGEST_SECS: f64 = 1200.0;

/// What a decoded file gives the message.
#[derive(Debug, PartialEq)]
pub struct Decoded {
   pub duration_secs: f64,
   /// One loudness value per point, 0 to 255.
   pub waveform:      Vec<u8>,
}

/// The sound files the plugin reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
   Wav,
   Ogg,
   Mp3,
}

impl Kind {
   /// What the file begins like.
   #[must_use]
   pub fn of(bytes: &[u8]) -> Option<Self> {
      if is_wav(bytes) {
         Some(Self::Wav)
      } else if packed::is_ogg(bytes) {
         Some(Self::Ogg)
      } else if packed::is_mp3(bytes) {
         Some(Self::Mp3)
      } else {
         None
      }
   }

   #[must_use]
   pub const fn content_type(self) -> &'static str {
      match self {
         Self::Wav => "audio/wav",
         Self::Ogg => "audio/ogg",
         Self::Mp3 => "audio/mpeg",
      }
   }

   const fn ending(self) -> &'static str {
      match self {
         Self::Wav => ".wav",
         Self::Ogg => ".ogg",
         Self::Mp3 => ".mp3",
      }
   }
}

/// Why a file can't be sent as a voice message.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
   /// Not a WAV, Ogg or MP3 file.
   NotSound,
   /// A file the plugin can't read, with the reason.
   Unreadable(&'static str),
   Empty,
   TooLong,
}

impl Refusal {
   /// What to tell the person.
   #[must_use]
   pub fn text(&self) -> String {
      match self {
         Self::NotSound => "only WAV, Ogg and MP3 files can be sent".to_owned(),
         Self::Unreadable(why) => format!("couldn't read the file: {why}"),
         Self::Empty => "the file has no sound in it".to_owned(),
         Self::TooLong => "voice messages here are capped at 20 minutes".to_owned(),
      }
   }
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
   Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
   Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Whether the bytes begin like a WAV file.
#[must_use]
pub fn is_wav(bytes: &[u8]) -> bool {
   bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE"
}

struct Format {
   float:    bool,
   channels: usize,
   rate:     u32,
   bits:     usize,
}

/// One sample of the frame's first channel up to `channels`, averaged, as 0.0 to 1.0 loudness.
fn frame_level(format: &Format, frame: &[u8]) -> f64 {
   let width = format.bits / 8;
   let mut sum = 0.0;
   for channel in 0..format.channels {
      let sample = &frame[channel * width..(channel + 1) * width];
      let value = match (format.float, format.bits) {
         (true, 32) => f64::from(f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]])),
         (true, _) => f64::from_le_bytes([
            sample[0], sample[1], sample[2], sample[3], sample[4], sample[5], sample[6], sample[7],
         ]),
         (false, 8) => (f64::from(sample[0]) - 128.0) / 128.0,
         (false, 16) => f64::from(i16::from_le_bytes([sample[0], sample[1]])) / 32768.0,
         (false, 24) => {
            let raw = i32::from_le_bytes([0, sample[0], sample[1], sample[2]]) >> 8;
            f64::from(raw) / 8_388_608.0
         },
         _ => f64::from(i32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]))
            / 2_147_483_648.0,
      };
      sum += value.abs();
   }
   #[expect(clippy::cast_precision_loss, reason = "a handful of channels")]
   let channels = format.channels as f64;
   (sum / channels).min(1.0)
}

/// Reads a sound file of `kind`.
///
/// # Errors
/// A [`Refusal`] saying why the file can't be used.
pub fn decode(kind: Kind, bytes: &[u8]) -> Result<Decoded, Refusal> {
   let read = match kind {
      Kind::Wav => return wav(bytes),
      Kind::Ogg => packed::ogg(bytes),
      Kind::Mp3 => packed::mp3(bytes),
   };
   let Packed { duration_secs, levels } = read.map_err(Refusal::Unreadable)?;
   if levels.is_empty() || duration_secs <= 0.0 {
      return Err(Refusal::Empty);
   }
   if duration_secs > LONGEST_SECS {
      return Err(Refusal::TooLong);
   }
   let points = points(duration_secs, levels.len());
   let mut peaks = vec![0.0_f64; points];
   for (index, level) in levels.iter().enumerate() {
      let peak = &mut peaks[index * points / levels.len()];
      *peak = peak.max(*level);
   }
   Ok(Decoded { duration_secs, waveform: waveform(&peaks) })
}

/// About ten points a second, at least one and at most Discord's 256 or one for each of `parts`.
fn points(duration_secs: f64, parts: usize) -> usize {
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a small count")]
   let wanted = (duration_secs * 10.0).ceil() as usize;
   wanted.clamp(1, MAX_POINTS).min(parts)
}

/// `peaks` as 0 to 255, the loudest at full height so quiet recordings still show.
fn waveform(peaks: &[f64]) -> Vec<u8> {
   let loudest = peaks.iter().copied().fold(0.0_f64, f64::max);
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 255")]
   peaks
      .iter()
      .map(|peak| if loudest > 0.0 { (peak / loudest * 255.0).round() as u8 } else { 0 })
      .collect()
}

/// Reads a WAV file (PCM of 8, 16, 24 or 32 bits, or 32 or 64-bit float) and works out its length
/// and a waveform from its real samples.
///
/// # Errors
/// A [`Refusal`] saying why the file can't be used.
fn wav(bytes: &[u8]) -> Result<Decoded, Refusal> {
   let mut format = None;
   let mut data = None;
   let mut at = 12;
   while at + 8 <= bytes.len() {
      let id = &bytes[at..at + 4];
      let size = le32(bytes, at + 4).ok_or(Refusal::Unreadable("it is cut short"))? as usize;
      let start = at + 8;
      // A streamed file may claim more data than it holds; use what is there.
      let end = start.saturating_add(size).min(bytes.len());
      if id == b"fmt " {
         let tag = le16(bytes, start).ok_or(Refusal::Unreadable("its format block is cut short"))?;
         let channels = le16(bytes, start + 2).unwrap_or(0) as usize;
         let rate = le32(bytes, start + 4).unwrap_or(0);
         let bits = le16(bytes, start + 14).unwrap_or(0) as usize;
         // 0xFFFE says the real kind in the first two bytes of its sub-format.
         let kind = if tag == 0xFFFE { le16(bytes, start + 24).unwrap_or(0) } else { tag };
         let float = match kind {
            1 => false,
            3 => true,
            _ => return Err(Refusal::Unreadable("it isn't plain PCM sound (it is compressed)")),
         };
         let widths_ok = if float { matches!(bits, 32 | 64) } else { matches!(bits, 8 | 16 | 24 | 32) };
         if !widths_ok || channels == 0 || channels > 16 || rate == 0 {
            return Err(Refusal::Unreadable("its sample size or channel count isn't one it knows"));
         }
         format = Some(Format { float, channels, rate, bits });
      } else if id == b"data" {
         data = Some(&bytes[start..end]);
         break;
      }
      // Chunks are padded to an even length.
      at = start.saturating_add(size).saturating_add(size & 1);
   }
   let format = format.ok_or(Refusal::Unreadable("it has no format block"))?;
   let data = data.ok_or(Refusal::Unreadable("it has no sound block"))?;
   let frame_size = format.channels * format.bits / 8;
   let frames = data.len() / frame_size;
   if frames == 0 {
      return Err(Refusal::Empty);
   }
   #[expect(clippy::cast_precision_loss, reason = "a length in seconds")]
   let duration_secs = frames as f64 / f64::from(format.rate);
   if duration_secs > LONGEST_SECS {
      return Err(Refusal::TooLong);
   }
   let points = points(duration_secs, frames);
   let mut peaks = vec![0.0_f64; points];
   for (index, frame) in data.chunks_exact(frame_size).enumerate() {
      let point = index * points / frames;
      let level = frame_level(&format, frame);
      if level > peaks[point] {
         peaks[point] = level;
      }
   }
   Ok(Decoded { duration_secs, waveform: waveform(&peaks) })
}

/// `bytes` as base64, with padding.
#[must_use]
pub fn base64(bytes: &[u8]) -> String {
   const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
   let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
   for chunk in bytes.chunks(3) {
      let a = u32::from(chunk[0]);
      let b = u32::from(*chunk.get(1).unwrap_or(&0));
      let c = u32::from(*chunk.get(2).unwrap_or(&0));
      let joined = a << 16 | b << 8 | c;
      out.push(char::from(ALPHABET[(joined >> 18) as usize & 63]));
      out.push(char::from(ALPHABET[(joined >> 12) as usize & 63]));
      out.push(if chunk.len() > 1 { char::from(ALPHABET[(joined >> 6) as usize & 63]) } else { '=' });
      out.push(if chunk.len() > 2 { char::from(ALPHABET[joined as usize & 63]) } else { '=' });
   }
   out
}

/// `name` for a file name Discord and a form header take: no folders, quotes or control
/// characters, ending the way `kind` does, `voice-message` when nothing is left.
#[must_use]
pub fn sent_name(name: &str, kind: Kind) -> String {
   let ending = kind.ending();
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
   if cleaned.is_empty() {
      format!("voice-message{ending}")
   } else if cleaned.to_lowercase().ends_with(ending) {
      cleaned
   } else {
      format!("{cleaned}{ending}")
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

/// The `payload_json` of the voice message: the flag, no text (Discord refuses text on a voice
/// message), and the one attachment `send-multipart` numbers 0.
#[must_use]
pub fn payload(filename: &str, decoded: &Decoded, nonce: u64) -> String {
   format!(
      "{{\"content\":\"\",\"flags\":{VOICE_MESSAGE_FLAG},\"nonce\":\"{nonce}\",\"attachments\":[{{\"id\":0,\
       \"filename\":{},\"duration_secs\":{:.3},\"waveform\":\"{}\"}}]}}",
      quoted(filename),
      decoded.duration_secs,
      base64(&decoded.waveform)
   )
}

/// `secs` as `m:ss`.
#[must_use]
pub fn length(secs: f64) -> String {
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "whole seconds")]
   let whole = secs.round() as u64;
   format!("{}:{:02}", whole / 60, whole % 60)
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

/// The question shown before sending.
#[must_use]
pub fn question(filename: &str, decoded: &Decoded, bytes: usize) -> String {
   format!(
      "Send {filename} ({}, {}) here as a voice message?",
      length(decoded.duration_secs),
      size(bytes)
   )
}

#[cfg(test)]
mod tests {
   use super::*;

   /// A mono 16-bit WAV at `rate` holding `samples`.
   fn wav16(rate: u32, samples: &[i16]) -> Vec<u8> {
      let data: Vec<u8> = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
      let mut out = Vec::new();
      out.extend_from_slice(b"RIFF");
      out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
      out.extend_from_slice(b"WAVEfmt ");
      out.extend_from_slice(&16u32.to_le_bytes());
      out.extend_from_slice(&1u16.to_le_bytes());
      out.extend_from_slice(&1u16.to_le_bytes());
      out.extend_from_slice(&rate.to_le_bytes());
      out.extend_from_slice(&(rate * 2).to_le_bytes());
      out.extend_from_slice(&2u16.to_le_bytes());
      out.extend_from_slice(&16u16.to_le_bytes());
      out.extend_from_slice(b"data");
      out.extend_from_slice(&(data.len() as u32).to_le_bytes());
      out.extend_from_slice(&data);
      out
   }

   #[test]
   fn reads_length_from_the_samples() {
      let file = wav16(8000, &vec![1000; 16000]);
      let decoded = wav(&file).unwrap();
      assert!((decoded.duration_secs - 2.0).abs() < 1e-9);
      assert_eq!(decoded.waveform.len(), 20);
   }

   #[test]
   fn waveform_follows_loudness() {
      // One second of quiet, then one second at four times the level.
      let mut samples = vec![2000i16; 8000];
      samples.extend(vec![8000i16; 8000]);
      let decoded = wav(&wav16(8000, &samples)).unwrap();
      assert_eq!(decoded.waveform.len(), 20);
      assert_eq!(decoded.waveform[0], 64);
      assert_eq!(decoded.waveform[19], 255);
   }

   #[test]
   fn silence_is_flat() {
      let decoded = wav(&wav16(8000, &[0; 800])).unwrap();
      assert!(decoded.waveform.iter().all(|point| *point == 0));
   }

   #[test]
   fn caps_the_points() {
      let decoded = wav(&wav16(8000, &vec![5; 8000 * 60])).unwrap();
      assert_eq!(decoded.waveform.len(), 256);
   }

   #[test]
   fn takes_a_tiny_file() {
      let decoded = wav(&wav16(8000, &[100, -200, 300])).unwrap();
      assert_eq!(decoded.waveform.len(), 1);
   }

   #[test]
   fn tells_kinds_apart() {
      assert_eq!(Kind::of(b"fLaC and more"), None);
      assert_eq!(Kind::of(b""), None);
      assert_eq!(Kind::of(b"OggS\0\x02"), Some(Kind::Ogg));
      assert_eq!(Kind::of(b"ID3\x04"), Some(Kind::Mp3));
      assert_eq!(Kind::of(&wav16(8000, &[1])), Some(Kind::Wav));
      assert!(decode(Kind::Ogg, b"OggS\0\x02cut").is_err());
   }

   #[test]
   fn refuses_compressed_and_empty_wavs() {
      let mut file = wav16(8000, &[1, 2, 3]);
      file[20] = 2; // ADPCM
      assert!(matches!(wav(&file), Err(Refusal::Unreadable(_))));
      assert_eq!(wav(&wav16(8000, &[])), Err(Refusal::Empty));
   }

   #[test]
   fn refuses_too_long() {
      let file = wav16(8000, &vec![1; 8000 * 1201]);
      assert_eq!(wav(&file), Err(Refusal::TooLong));
   }

   #[test]
   fn survives_cut_files() {
      let mut file = wav16(8000, &vec![9; 100]);
      file.truncate(30);
      assert!(wav(&file).is_err());
      // A data size larger than what follows is read as far as it goes.
      let mut file = wav16(8000, &vec![9; 100]);
      file[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
      assert!(wav(&file).is_ok());
   }

   #[test]
   fn skips_other_chunks_and_pads_odd_ones() {
      let plain = wav16(8000, &vec![500; 800]);
      let mut file = plain[..36].to_vec();
      file.extend_from_slice(b"LIST");
      file.extend_from_slice(&3u32.to_le_bytes());
      file.extend_from_slice(&[1, 2, 3, 0]);
      file.extend_from_slice(&plain[36..]);
      assert_eq!(wav(&file), wav(&plain));
   }

   #[test]
   fn reads_float_and_stereo() {
      let mut out = Vec::new();
      let data: Vec<u8> = [0.5f32, -0.5, 0.25, 0.25].iter().flat_map(|s| s.to_le_bytes()).collect();
      out.extend_from_slice(b"RIFF\0\0\0\0WAVEfmt ");
      out.extend_from_slice(&16u32.to_le_bytes());
      out.extend_from_slice(&3u16.to_le_bytes());
      out.extend_from_slice(&2u16.to_le_bytes());
      out.extend_from_slice(&4u32.to_le_bytes());
      out.extend_from_slice(&32u32.to_le_bytes());
      out.extend_from_slice(&8u16.to_le_bytes());
      out.extend_from_slice(&32u16.to_le_bytes());
      out.extend_from_slice(b"data");
      out.extend_from_slice(&(data.len() as u32).to_le_bytes());
      out.extend_from_slice(&data);
      let decoded = wav(&out).unwrap();
      assert!((decoded.duration_secs - 0.5).abs() < 1e-9);
      assert_eq!(decoded.waveform, vec![255, 128]);
   }

   #[test]
   fn encodes_base64() {
      assert_eq!(base64(b""), "");
      assert_eq!(base64(b"f"), "Zg==");
      assert_eq!(base64(b"fo"), "Zm8=");
      assert_eq!(base64(b"foo"), "Zm9v");
      assert_eq!(base64(&[0, 128, 255]), "AID/");
   }

   #[test]
   fn cleans_names() {
      assert_eq!(sent_name("C:\\a\\hello.wav", Kind::Wav), "hello.wav");
      assert_eq!(sent_name("hi\"x", Kind::Ogg), "hi_x.ogg");
      assert_eq!(sent_name("", Kind::Mp3), "voice-message.mp3");
      assert_eq!(sent_name("Song.WAV", Kind::Wav), "Song.WAV");
   }

   #[test]
   fn builds_the_payload() {
      let decoded = Decoded { duration_secs: 1.5, waveform: vec![0, 128, 255] };
      let body = payload("a.wav", &decoded, 7);
      assert_eq!(
         body,
         "{\"content\":\"\",\"flags\":8192,\"nonce\":\"7\",\"attachments\":[{\"id\":0,\
          \"filename\":\"a.wav\",\"duration_secs\":1.500,\"waveform\":\"AID/\"}]}"
      );
   }

   #[test]
   fn writes_lengths_and_questions() {
      assert_eq!(length(65.4), "1:05");
      assert_eq!(size(2048), "2 KB");
      let decoded = Decoded { duration_secs: 3.0, waveform: vec![1] };
      assert_eq!(question("a.wav", &decoded, 1 << 20), "Send a.wav (0:03, 1.0 MB) here as a voice message?");
   }

   #[test]
   fn says_why() {
      assert!(Refusal::NotSound.text().contains("WAV"));
      assert!(Refusal::TooLong.text().contains("20 minutes"));
   }
}
