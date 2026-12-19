/// Returns a sole HTTP(S) link when the message cannot refer to several links.
#[must_use]
pub fn standalone_link(content: &str) -> Option<&str> {
   let trimmed = content.trim();
   let url = trimmed
      .strip_prefix('<')
      .and_then(|inner| inner.strip_suffix('>'))
      .unwrap_or(trimmed);
   if url.chars().any(|ch| ch.is_whitespace() || ch.is_control() || matches!(ch, '<' | '>')) {
      return None;
   }

   let (scheme, rest) = url.split_once("://")?;
   if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
      return None;
   }

   let host = rest.split(['/', '?', '#']).next()?;
   (!host.is_empty()).then_some(url)
}

#[cfg(test)]
mod tests {
   use super::standalone_link;

   #[test]
   fn copies_the_exact_url_including_query_and_fragment() {
      let url = "https://example.test/photo?size=large&format=png#preview";
      assert_eq!(standalone_link(url), Some(url));
   }

   #[test]
   fn unwraps_discord_preview_suppression_and_preserves_case() {
      assert_eq!(standalone_link("  <HTTP://example.test/Photo>\n"), Some("HTTP://example.test/Photo"));
   }

   #[test]
   fn hides_the_action_when_the_message_has_no_unambiguous_link() {
      for content in [
         "",
         "https://",
         "https:///missing-host",
         "ftp://example.test/file",
         "look https://example.test/",
         "https://one.test https://two.test",
         "[caption](https://example.test)",
         "<https://example.test",
      ] {
         assert_eq!(standalone_link(content), None, "{content:?}");
      }
   }
}

/// Display just the filename, keeping signed download parameters out of the picker.
pub fn file_label(url: &str) -> &str {
   let path = url.split(['?', '#']).next().unwrap_or_default();
   path.rsplit('/').find(|part| !part.is_empty()).unwrap_or("Media")
}

#[test]
fn picker_omits_query_and_fragment() {
   assert_eq!(file_label("https://example.test/a/cat.png?size=123#page"), "cat.png");
   assert_eq!(file_label("https://example.test/b/dog.mp4#x"), "dog.mp4");
}
