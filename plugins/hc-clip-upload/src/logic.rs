//! Clip Upload's logic: which files Discord takes as a clip, and the JSON its upload and send
//! take.

/// Endings Discord plays as a clip: MP4 with H.264 video and AAC sound.
const CLIP_KINDS: &[&str] = &["mp4", "m4v"];

/// What a clip carries besides its bytes.
pub struct Clip {
   pub filename:     String,
   pub size:         usize,
   pub title:        String,
   pub spoiler:      bool,
   /// When it was made, as Discord's ISO 8601 text.
   pub created_at:   String,
   pub participants: Vec<u64>,
}

/// Whether Discord takes a file named `filename` of type `content_type` as a clip.
#[must_use]
pub fn is_clip_file(filename: &str, content_type: &str) -> bool {
   let ending = filename.rsplit_once('.').map(|(_, ending)| ending.to_lowercase());
   content_type.split(';').next().is_some_and(|kind| kind.trim().eq_ignore_ascii_case("video/mp4"))
      || ending.is_some_and(|ending| CLIP_KINDS.contains(&ending.as_str()))
}

/// The clip's title: `wanted` when given, else the file's name without its ending.
#[must_use]
pub fn title(wanted: &str, filename: &str) -> String {
   let wanted = wanted.trim();
   if !wanted.is_empty() {
      return wanted.chars().take(100).collect();
   }
   match filename.rsplit_once('.') {
      Some((stem, _)) if !stem.trim().is_empty() => stem.trim().to_owned(),
      _ => "Clip".to_owned(),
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

/// The clip fields Discord's upload and its message both carry.
fn clip_fields(clip: &Clip) -> String {
   let participants: Vec<String> = clip.participants.iter().map(|id| format!("\"{id}\"")).collect();
   format!(
      "\"is_clip\":true,\"is_spoiler\":{},\"title\":{},\"clip_created_at\":{},\
       \"clip_participant_ids\":[{}]",
      clip.spoiler,
      quoted(&clip.title),
      quoted(&clip.created_at),
      participants.join(",")
   )
}

/// The body of `POST /channels/{id}/attachments` for the clip.
#[must_use]
pub fn upload_request(clip: &Clip) -> String {
   format!(
      "{{\"files\":[{{\"id\":\"0\",\"filename\":{},\"file_size\":{},{},\
       \"original_content_type\":\"video/mp4\"}}]}}",
      quoted(&clip.filename),
      clip.size,
      clip_fields(clip)
   )
}

/// The body of `POST /channels/{id}/messages` sending the uploaded clip with `text`.
#[must_use]
pub fn message_body(text: &str, clip: &Clip, uploaded_filename: &str, nonce: u64) -> String {
   format!(
      "{{\"content\":{},\"nonce\":\"{nonce}\",\"attachments\":[{{\"id\":\"0\",\"filename\":{},\
       \"filesize\":{},\"uploaded_filename\":{},{}}}]}}",
      quoted(text.trim()),
      quoted(&clip.filename),
      clip.size,
      quoted(uploaded_filename),
      clip_fields(clip)
   )
}

/// Whether Discord's answer to an upload says the file is over the account's limit.
#[must_use]
pub fn too_big(status: u16, body: &str) -> bool {
   status == 413 || body.contains("\"code\": 40005") || body.contains("\"code\":40005")
}

/// The API path that throws away an upload no message took, each part of its stored name
/// percent-encoded.
#[must_use]
pub fn discard_path(uploaded_filename: &str) -> String {
   let parts: Vec<String> = uploaded_filename
      .split('/')
      .map(|part| {
         part
            .bytes()
            .map(|byte| {
               if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                  char::from(byte).to_string()
               } else {
                  format!("%{byte:02X}")
               }
            })
            .collect()
      })
      .collect();
   format!("/attachments/{}", parts.join("/"))
}

/// `ms` since the Unix epoch as ISO 8601 in UTC, like `2026-12-12T15:04:06.000Z`.
#[must_use]
pub fn iso_time(ms: u64) -> String {
   let seconds = ms / 1000;
   let (year, month, day) = civil(seconds / 86_400);
   let of_day = seconds % 86_400;
   format!(
      "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
      of_day / 3600,
      (of_day % 3600) / 60,
      of_day % 60,
      ms % 1000
   )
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

/// The question asked before the clip is sent.
#[must_use]
pub fn question(clip: &Clip) -> String {
   format!("Send {} ({}) here as a clip called \"{}\"?", clip.filename, size(clip.size), clip.title)
}

#[cfg(test)]
mod tests {
   use super::*;

   fn clip() -> Clip {
      Clip {
         filename:     "run.mp4".to_owned(),
         size:         2048,
         title:        "Best \"run\"".to_owned(),
         spoiler:      false,
         created_at:   "2026-12-12T15:04:06.000Z".to_owned(),
         participants: vec![1, 22],
      }
   }

   #[test]
   fn knows_clip_files() {
      assert!(is_clip_file("a.MP4", ""));
      assert!(is_clip_file("a.m4v", "application/octet-stream"));
      assert!(is_clip_file("clip", "video/mp4; codecs=avc1"));
      assert!(!is_clip_file("a.mkv", "video/x-matroska"));
      assert!(!is_clip_file("mp4", ""));
   }

   #[test]
   fn picks_titles() {
      assert_eq!(title("  Ace  ", "a.mp4"), "Ace");
      assert_eq!(title("", "my run.mp4"), "my run");
      assert_eq!(title("", ".mp4"), "Clip");
      assert_eq!(title(&"x".repeat(300), "a.mp4").len(), 100);
   }

   #[test]
   fn builds_bodies() {
      assert_eq!(
         upload_request(&clip()),
         "{\"files\":[{\"id\":\"0\",\"filename\":\"run.mp4\",\"file_size\":2048,\"is_clip\":true,\
          \"is_spoiler\":false,\"title\":\"Best \\\"run\\\"\",\
          \"clip_created_at\":\"2026-12-12T15:04:06.000Z\",\"clip_participant_ids\":[\"1\",\"22\"],\
          \"original_content_type\":\"video/mp4\"}]}"
      );
      let mut alone = clip();
      alone.participants.clear();
      alone.spoiler = true;
      assert_eq!(
         message_body(" gg\n", &alone, "u/1/run.mp4", 9),
         "{\"content\":\"gg\",\"nonce\":\"9\",\"attachments\":[{\"id\":\"0\",\
          \"filename\":\"run.mp4\",\
          \"filesize\":2048,\"uploaded_filename\":\"u/1/run.mp4\",\"is_clip\":true,\
          \"is_spoiler\":true,\"title\":\"Best \\\"run\\\"\",\
          \"clip_created_at\":\"2026-12-12T15:04:06.000Z\",\"clip_participant_ids\":[]}]}"
      );
   }

   #[test]
   fn reads_refusals() {
      assert!(too_big(413, ""));
      assert!(too_big(400, "{\"message\": \"Request entity too large\", \"code\": 40005}"));
      assert!(!too_big(400, "{\"code\": 50035}"));
   }

   #[test]
   fn encodes_discard_paths() {
      assert_eq!(discard_path("a b/c.mp4"), "/attachments/a%20b/c.mp4");
   }

   #[test]
   fn writes_times() {
      assert_eq!(iso_time(1_797_087_846_123), "2026-12-12T15:04:06.123Z");
      assert_eq!(iso_time(0), "1970-01-01T00:00:00.000Z");
      assert_eq!(iso_time(951_782_400_000), "2000-02-29T00:00:00.000Z");
   }

   #[test]
   fn asks() {
      assert_eq!(question(&clip()), "Send run.mp4 (2 KB) here as a clip called \"Best \"run\"\"?");
      assert_eq!(size(3 << 20), "3.0 MB");
   }
}
