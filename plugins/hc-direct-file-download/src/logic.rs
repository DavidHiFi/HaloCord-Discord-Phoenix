/// Allows only HTTPS attachment URLs on Discord's CDN or media proxy.
#[must_use]
pub fn attachment_url(url: &str) -> bool {
   let Some((scheme, rest)) = url.split_once("://") else { return false };
   let Some((host, path)) = rest.split_once('/') else { return false };
   scheme.eq_ignore_ascii_case("https")
      && (host.eq_ignore_ascii_case("cdn.discordapp.com")
         || host.eq_ignore_ascii_case("media.discordapp.net"))
      && path.starts_with("attachments/")
      && !url.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\')
}

/// The original attachment URL, then the proxy if it differs and is usable.
#[must_use]
pub fn sources(url: Option<&str>, proxy: Option<&str>) -> Vec<String> {
   let original = url.filter(|link| attachment_url(link));
   let alternate = proxy.filter(|link| Some(*link) != original && attachment_url(link));
   [original, alternate].into_iter().flatten().map(str::to_owned).collect()
}

/// A filename to suggest to the save dialog.
#[must_use]
pub fn file_name(name: Option<&str>) -> String {
   let name = name.unwrap_or_default().trim().trim_end_matches(['.', ' ']);
   if name.is_empty()
      || name.contains(|c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c))
   {
      return "attachment".to_owned();
   }
   let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
   if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
      || ["COM", "LPT"].iter().any(|prefix| {
         stem.strip_prefix(prefix).is_some_and(|digit| {
            matches!(digit, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
         })
      })
   {
      return format!("attachment-{name}");
   }
   name.to_owned()
}

#[cfg(test)]
mod tests {
   use super::*;

   const ORIGINAL: &str = "https://cdn.discordapp.com/attachments/12/34/map.zip?ex=1&hm=abc";
   const PROXY: &str = "https://media.discordapp.net/attachments/12/34/map.zip?ex=2&hm=def";

   #[test]
   fn preserves_signed_links_and_prefers_original() {
      assert_eq!(sources(Some(ORIGINAL), Some(PROXY)), [ORIGINAL, PROXY]);
      assert_eq!(sources(Some(ORIGINAL), Some(ORIGINAL)), [ORIGINAL]);
      assert_eq!(sources(None, Some(PROXY)), [PROXY]);
   }

   #[test]
   fn skips_blocked_sources() {
      for link in [
         "http://cdn.discordapp.com/attachments/1/2/a",
         "https://cdn.discordapp.com.evil.example/attachments/1/2/a",
         "https://cdn.discordapp.com@evil.example/attachments/1/2/a",
         "https://cdn.discordapp.com\\@evil.example/attachments/1/2/a",
         "https://cdn.discordapp.com/avatars/1/a",
         "https://cdn.discordapp.com/attachments/1/2/bad name",
      ] {
         assert!(!attachment_url(link), "{link}");
         assert_eq!(sources(Some(link), Some(PROXY)), [PROXY]);
      }
      assert!(sources(Some(""), None).is_empty());
   }

   #[test]
   fn suggests_safe_names() {
      assert_eq!(file_name(Some(" map.zip ")), "map.zip");
      assert_eq!(file_name(Some("résumé.png")), "résumé.png");
      assert_eq!(file_name(Some("../bad.zip")), "attachment");
      assert_eq!(file_name(Some("C:\\bad.zip")), "attachment");
      assert_eq!(file_name(Some("..")), "attachment");
      assert_eq!(file_name(Some("NUL.txt")), "attachment-NUL.txt");
      assert_eq!(file_name(Some("LPT¹.png")), "attachment-LPT¹.png");
      assert_eq!(file_name(None), "attachment");
   }
}
