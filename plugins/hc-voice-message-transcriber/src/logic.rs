//! Pure helpers for Voice Message Transcriber: spotting audio, building the upload and tidying
//! what the speech server sends back. Nothing here touches the host, so it tests on its own.

/// File endings Discord plays as audio.
const AUDIO_ENDINGS: [&str; 9] = [".ogg", ".oga", ".opus", ".mp3", ".wav", ".m4a", ".flac", ".aac", ".weba"];

/// Markers whisper.cpp writes for stretches with no words.
const QUIET_MARKERS: [&str; 6] = ["[BLANK_AUDIO]", "[ Silence ]", "[silence]", "(silence)", "[MUSIC]", "[Music]"];

/// Whether an attachment with this content type and file name is audio.
#[must_use]
pub fn is_audio(content_type: Option<&str>, filename: Option<&str>) -> bool {
   if let Some(kind) = content_type
      && kind.trim().to_ascii_lowercase().starts_with("audio/")
   {
      return true;
   }
   filename.is_some_and(|name| {
      let lower = name.trim().to_ascii_lowercase();
      AUDIO_ENDINGS.iter().any(|ending| lower.ends_with(ending))
   })
}

/// Whether `url` points at Discord's own file servers, the only place audio is fetched from.
#[must_use]
pub fn is_discord_file(url: &str) -> bool {
   let Some(rest) = url.strip_prefix("https://") else {
      return false;
   };
   let host = rest.split(['/', '?', '#']).next().unwrap_or_default().to_ascii_lowercase();
   matches!(host.as_str(), "cdn.discordapp.com" | "media.discordapp.net")
}

/// Whether `url` is a web address the speech server could sit at.
#[must_use]
pub fn is_server_url(url: &str) -> bool {
   let lower = url.trim().to_ascii_lowercase();
   let rest = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://"));
   rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/') && !rest.contains(char::is_whitespace))
}

/// Whether the speech server sits on this computer, so audio stays on the machine.
#[must_use]
pub fn is_local_server(url: &str) -> bool {
   let lower = url.trim().to_ascii_lowercase();
   let Some(rest) = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://")) else {
      return false;
   };
   let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
   let host = if let Some(inner) = authority.strip_prefix('[') {
      inner.split(']').next().unwrap_or_default()
   } else {
      authority.split(':').next().unwrap_or_default()
   };
   host == "localhost" || host == "::1" || host.starts_with("127.")
}

/// A multipart boundary built from `seed`, long enough that audio bytes will not hold it.
#[must_use]
pub fn boundary(seed: u64) -> String {
   format!("----HaloCordTranscriber{seed:016x}{:016x}", seed.rotate_left(29) ^ 0x9e37_79b9_7f4a_7c15)
}

/// Keeps a form value or file name to one plain line, so it cannot break the form apart.
fn header_safe(text: &str) -> String {
   text.chars().filter(|c| !c.is_control()).map(|c| if c == '"' { '\'' } else { c }).collect()
}

/// A `multipart/form-data` body with the audio under `field` and each `(name, value)` pair as
/// a plain field. Empty values are left out.
#[must_use]
pub fn multipart(
   boundary: &str,
   field: &str,
   filename: &str,
   content_type: &str,
   audio: &[u8],
   fields: &[(&str, &str)],
) -> Vec<u8> {
   let mut body = Vec::with_capacity(audio.len() + 512);
   for (name, value) in fields.iter().filter(|(name, value)| !name.trim().is_empty() && !value.trim().is_empty()) {
      body.extend_from_slice(
         format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{}\r\n",
            header_safe(name.trim()),
            value.trim()
         )
         .as_bytes(),
      );
   }
   body.extend_from_slice(
      format!(
         "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
         header_safe(field.trim()),
         header_safe(filename),
         header_safe(content_type)
      )
      .as_bytes(),
   );
   body.extend_from_slice(audio);
   body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
   body
}

/// The `Content-Type` header for a body built with `boundary`.
#[must_use]
pub fn form_type(boundary: &str) -> String {
   format!("multipart/form-data; boundary={boundary}")
}

/// What the server heard, with silence markers dropped and spacing evened out. Empty when
/// nothing was said.
#[must_use]
pub fn tidy(text: &str) -> String {
   let mut cleaned = text.to_owned();
   for marker in QUIET_MARKERS {
      cleaned = cleaned.replace(marker, " ");
   }
   cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The line shown under the message.
#[must_use]
pub fn line(text: &str) -> String {
   if text.is_empty() { "Transcript: (no speech heard)".to_owned() } else { format!("Transcript: {text}") }
}

/// The language field to send, or nothing for auto detection.
#[must_use]
pub fn language(setting: &str) -> &str {
   let trimmed = setting.trim();
   if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") { "" } else { trimmed }
}

/// The largest download in bytes for a size setting in megabytes, kept between 1 and 60.
#[must_use]
pub fn byte_limit(megabytes: f64) -> usize {
   let clamped = if megabytes.is_finite() { megabytes.clamp(1.0, 60.0) } else { 25.0 };
   (clamped * 1024.0 * 1024.0) as usize
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn spots_audio_by_type_or_name() {
      assert!(is_audio(Some("audio/ogg"), None));
      assert!(is_audio(Some(" Audio/MPEG "), Some("x.bin")));
      assert!(is_audio(None, Some("voice-message.ogg")));
      assert!(is_audio(Some("application/octet-stream"), Some("Song.MP3")));
      assert!(!is_audio(Some("image/png"), Some("cat.png")));
      assert!(!is_audio(None, None));
      assert!(!is_audio(Some("video/mp4"), Some("clip.mp4")));
   }

   #[test]
   fn only_discord_file_hosts() {
      assert!(is_discord_file("https://cdn.discordapp.com/attachments/1/2/voice-message.ogg?ex=1"));
      assert!(is_discord_file("https://media.discordapp.net/attachments/1/2/a.ogg"));
      assert!(!is_discord_file("http://cdn.discordapp.com/a.ogg"));
      assert!(!is_discord_file("https://cdn.discordapp.com.evil.test/a.ogg"));
      assert!(!is_discord_file("https://evil.test/cdn.discordapp.com/a.ogg"));
   }

   #[test]
   fn reads_server_urls() {
      assert!(is_server_url("http://127.0.0.1:8080/inference"));
      assert!(is_server_url(" https://speech.lan/v1/audio/transcriptions "));
      assert!(!is_server_url("ftp://x"));
      assert!(!is_server_url("http://"));
      assert!(!is_server_url("http:///path"));
      assert!(!is_server_url("http://a b"));
   }

   #[test]
   fn knows_local_servers() {
      assert!(is_local_server("http://127.0.0.1:8080/inference"));
      assert!(is_local_server("http://localhost:9000"));
      assert!(is_local_server("http://[::1]:8080/x"));
      assert!(!is_local_server("http://192.168.0.5:8080/inference"));
      assert!(!is_local_server("https://api.example.com/v1/audio/transcriptions"));
      assert!(!is_local_server("http://localhost.evil.test/"));
   }

   #[test]
   fn builds_a_form() {
      let edge = boundary(7);
      let body = multipart(&edge, "file", "voice-message.ogg", "audio/ogg", b"OggS", &[
         ("response_format", "json"),
         ("language", ""),
         ("model", "base"),
      ]);
      let text = String::from_utf8_lossy(&body);
      assert!(text.starts_with(&format!("--{edge}\r\n")));
      assert!(text.contains("name=\"response_format\"\r\n\r\njson\r\n"));
      assert!(!text.contains("name=\"language\""));
      assert!(text.contains("name=\"model\"\r\n\r\nbase\r\n"));
      assert!(text.contains("name=\"file\"; filename=\"voice-message.ogg\"\r\nContent-Type: audio/ogg\r\n\r\nOggS\r\n"));
      assert!(text.ends_with(&format!("--{edge}--\r\n")));
      assert_eq!(form_type(&edge), format!("multipart/form-data; boundary={edge}"));
   }

   #[test]
   fn form_names_stay_on_one_line() {
      let body = multipart("b", "fi\r\nle\"", "a\"b\n.ogg", "audio/ogg", b"", &[]);
      let text = String::from_utf8_lossy(&body);
      assert!(text.contains("name=\"file'\"; filename=\"a'b.ogg\""));
   }

   #[test]
   fn boundaries_differ_by_seed() {
      assert_ne!(boundary(1), boundary(2));
      assert!(boundary(0).len() > 40);
   }

   #[test]
   fn tidies_what_was_heard() {
      assert_eq!(tidy("  hello\n  there [BLANK_AUDIO] "), "hello there");
      assert_eq!(tidy("[BLANK_AUDIO]"), "");
      assert_eq!(line(""), "Transcript: (no speech heard)");
      assert_eq!(line("hi"), "Transcript: hi");
   }

   #[test]
   fn reads_language_and_limits() {
      assert_eq!(language("auto"), "");
      assert_eq!(language(" AUTO "), "");
      assert_eq!(language(" en "), "en");
      assert_eq!(byte_limit(25.0), 25 * 1024 * 1024);
      assert_eq!(byte_limit(0.0), 1024 * 1024);
      assert_eq!(byte_limit(f64::NAN), 25 * 1024 * 1024);
      assert_eq!(byte_limit(500.0), 60 * 1024 * 1024);
   }
}
