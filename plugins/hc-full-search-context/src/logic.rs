/// The server in the cache key of a channel, `server:channel` with both
/// padded to 20 digits. `Some(None)` is a DM, which Discord files under 0.
pub fn server(key: &str) -> Option<Option<u64>> {
   let (server, _) = key.split_once(':')?;
   let server: u64 = server.parse().ok()?;
   Some((server != 0).then_some(server))
}

/// Whether an attachment is a picture, by its type or else its name.
pub fn is_picture(kind: Option<&str>, name: Option<&str>) -> bool {
   if let Some(kind) = kind {
      return kind.starts_with("image/");
   }
   name
      .and_then(|name| name.rsplit_once('.'))
      .is_some_and(|(_, end)| {
         ["png", "jpg", "jpeg", "gif", "webp", "avif"]
            .iter()
            .any(|known| known.eq_ignore_ascii_case(end))
      })
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn servers() {
      assert_eq!(server("00000000000000000042:00000000000000000007"), Some(Some(42)));
      assert_eq!(server("00000000000000000000:00000000000000000007"), Some(None));
      assert_eq!(server("7"), None);
      assert_eq!(server("x:7"), None);
   }

   #[test]
   fn pictures() {
      assert!(is_picture(Some("image/png"), None));
      assert!(!is_picture(Some("video/mp4"), Some("a.png")));
      assert!(is_picture(None, Some("cat.PNG")));
      assert!(!is_picture(None, Some("png")));
      assert!(!is_picture(None, None));
   }
}
