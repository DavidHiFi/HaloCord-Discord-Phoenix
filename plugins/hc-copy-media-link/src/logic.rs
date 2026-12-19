/// Returns a sole HTTP(S) link when the message cannot refer to several links.
#[must_use]
pub fn standalone_link(content: &str) -> Option<&str> {
   let trimmed = content.trim();
   let trimmed = if let Some(markdown) = trimmed.strip_prefix('[') {
      let (label, target) = markdown.split_once("](")?;
      let target = target.strip_suffix(')')?;
      // Only take a complete, simple link when there is no clicked target to disambiguate it.
      if label.is_empty() || label.contains(['[', ']', '\\']) || target.contains(['(', ')', '\\']) {
         return None;
      }
      target
   } else {
      trimmed
   };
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

pub fn push_media_link(
   links: &mut Vec<String>,
   prefer_proxy: bool,
   direct: impl FnOnce() -> Option<String>,
   proxy: impl FnOnce() -> Option<String>,
) {
   let has_url = |url: &String| !url.trim().is_empty();
   let link = if prefer_proxy {
      proxy().filter(has_url).or_else(direct)
   } else {
      direct().filter(has_url).or_else(proxy)
   };
   if let Some(link) = link.as_deref().map(str::trim).filter(|url| !url.is_empty())
      && !links.iter().any(|seen| seen == link)
   {
      links.push(link.to_owned());
   }
}

#[cfg(test)]
mod tests {
   use super::{push_media_link, standalone_link};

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
   fn copies_the_destination_of_a_single_labelled_link() {
      assert_eq!(
         standalone_link("[View photo](https://example.test/photo?size=large#preview)"),
         Some("https://example.test/photo?size=large#preview")
      );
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
         "look [caption](https://example.test)",
         "[one](https://one.test) [two](https://two.test)",
         "[one](https://one.test)and[another](https://two.test)",
         "[caption](https://example.test/path))",
         "<https://example.test",
      ] {
         assert_eq!(standalone_link(content), None, "{content:?}");
      }
   }

   #[test]
   fn keeps_the_preferred_url_with_its_original_query_and_fragment() {
      let direct = "https://cdn.example.test/photo.png?ex=abc&is=def&hm=a%2Bb#full";
      let proxy = "https://media.example.test/photo.png?width=640&format=webp";
      let mut links = Vec::new();
      push_media_link(&mut links, false, || Some(direct.to_owned()), || panic!("unused proxy"));
      push_media_link(&mut links, true, || panic!("unused direct URL"), || Some(proxy.to_owned()));
      assert_eq!(links, [direct, proxy]);
   }

   #[test]
   fn falls_back_when_the_preferred_url_is_blank_or_missing() {
      let direct = "https://cdn.example.test/photo.png?ex=abc&hm=def";
      let proxy = "https://media.example.test/video.mp4?width=640";
      let mut links = Vec::new();
      push_media_link(&mut links, true, || Some(direct.to_owned()), || Some(" \t".to_owned()));
      push_media_link(&mut links, false, || None, || Some(proxy.to_owned()));
      push_media_link(&mut links, false, || Some(String::new()), || Some(" ".to_owned()));
      assert_eq!(links, [direct, proxy]);
   }

   #[test]
   fn keeps_distinct_urls_in_the_order_they_were_found() {
      let mut links = Vec::new();
      for url in [" https://example.test/a ", "https://example.test/b", "https://example.test/a"] {
         push_media_link(&mut links, false, || Some(url.to_owned()), || None);
      }
      assert_eq!(links, ["https://example.test/a", "https://example.test/b"]);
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
