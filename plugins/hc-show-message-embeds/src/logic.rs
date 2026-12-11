//! Finding the links in a message and matching them to the previews Discord made.

/// The links in `content`, in order, without repeats. Links in `<...>` count too: that is
/// how people send a link without a preview, and showing one anyway is the point.
#[must_use]
pub fn links(content: &str) -> Vec<String> {
   let mut out: Vec<String> = Vec::new();
   let mut rest = content;
   while let Some(start) = rest.find("http") {
      let tail = &rest[start..];
      let body = tail.strip_prefix("https://").or_else(|| tail.strip_prefix("http://"));
      if body.is_none_or(str::is_empty) {
         rest = &tail[4..];
         continue;
      }
      let end = tail.find(|ch: char| ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '|')).unwrap_or(tail.len());
      let mut link = &tail[..end];
      while let Some(last) = link.chars().last() {
         let unbalanced = last == ')' && link.matches('(').count() < link.matches(')').count();
         if matches!(last, '.' | ',' | '!' | '?' | ';' | ':' | '*' | '_' | '~' | '\'') || unbalanced {
            link = &link[..link.len() - last.len_utf8()];
         } else {
            break;
         }
      }
      if link.len() > "https://".len() && !out.iter().any(|seen| seen == link) {
         out.push(link.to_owned());
      }
      rest = &tail[end..];
   }
   out
}

fn query<'a>(url: &'a str, key: &str) -> Option<&'a str> {
   let query = url.split_once('?')?.1.split('#').next()?;
   query.split('&').find_map(|pair| {
      let (name, value) = pair.split_once('=')?;
      (name == key).then_some(value)
   })
}

fn seconds(text: &str) -> u64 {
   let mut total = 0;
   let mut number = 0;
   for ch in text.chars() {
      match ch {
         '0'..='9' => number = number * 10 + u64::from(ch as u8 - b'0'),
         'h' => (total, number) = (total + number * 3600, 0),
         'm' => (total, number) = (total + number * 60, 0),
         's' => (total, number) = (total + number, 0),
         _ => return 0,
      }
   }
   total + number
}

fn youtube(url: &str) -> Option<String> {
   let without = url.split_once("://").map_or(url, |(_, rest)| rest);
   let host_end = without.find('/').unwrap_or(without.len());
   let host = without[..host_end].trim_start_matches("www.").trim_start_matches("m.");
   let path = &without[host_end..];
   let id = match host {
      "youtu.be" => path.trim_start_matches('/').split(['?', '#', '/']).next()?,
      "youtube.com" => {
         if path.starts_with("/watch") {
            query(url, "v")?
         } else {
            ["/shorts/", "/embed/", "/v/"]
               .iter()
               .find_map(|prefix| path.strip_prefix(prefix))?
               .split(['?', '#', '/'])
               .next()?
         }
      },
      _ => return None,
   };
   if id.len() != 11 || !id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_') {
      return None;
   }
   let start = query(url, "start").or_else(|| query(url, "t")).map_or(0, seconds);
   Some(if start > 0 {
      format!("https://www.youtube.com/watch?v={id}&start={start}")
   } else {
      format!("https://www.youtube.com/watch?v={id}")
   })
}

/// `url` as the preview Discord makes for it names it: YouTube links in `watch?v=` form,
/// x.com as twitter.com, TikTok with its web view flag.
#[must_use]
pub fn normalise(url: &str) -> String {
   if let Some(link) = youtube(url) {
      return link;
   }
   for (from, to) in [("://x.com", "://twitter.com"), ("://www.x.com", "://www.twitter.com")] {
      if let Some(at) = url.find(from)
         && url[..at].chars().all(|ch| ch.is_ascii_alphabetic())
      {
         return format!("{}{to}{}", &url[..at], &url[at + from.len()..]);
      }
   }
   let tiktok = url.contains("://tiktok.com") || url.contains("://www.tiktok.com");
   if tiktok && query(url, "enable_tiktok_webview").is_none() {
      let joiner = if url.contains('?') { '&' } else { '?' };
      return format!("{url}{joiner}enable_tiktok_webview=true");
   }
   url.to_owned()
}

/// The links in `content` that no preview in `embedded` covers yet, at most `most`.
#[must_use]
pub fn missing(content: &str, embedded: &[String], most: usize) -> Vec<String> {
   links(content)
      .into_iter()
      .filter(|link| {
         let normal = normalise(link);
         !embedded.iter().any(|url| url == link || *url == normal)
      })
      .take(most)
      .collect()
}

/// Indices of the previews in `embedded` whose link is in `content`, so a hidden one can come
/// back with a show.
#[must_use]
pub fn removable(content: &str, embedded: &[Option<String>]) -> Vec<u32> {
   let found: Vec<String> = links(content).iter().flat_map(|link| [link.clone(), normalise(link)]).collect();
   embedded
      .iter()
      .enumerate()
      .filter(|(_, url)| url.as_ref().is_some_and(|url| found.contains(url)))
      .filter_map(|(index, _)| u32::try_from(index).ok())
      .collect()
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn finds_links() {
      let text = "see https://a.example/x, and (https://b.example/y) or <https://c.example/z> \
                  https://a.example/x https://en.wikipedia.org/wiki/Rust_(language).";
      assert_eq!(
         links(text),
         [
            "https://a.example/x",
            "https://b.example/y",
            "https://c.example/z",
            "https://en.wikipedia.org/wiki/Rust_(language)",
         ]
      );
      assert!(links("http https:// httpx").is_empty());
   }

   #[test]
   fn normalises_like_discord() {
      assert_eq!(normalise("https://youtu.be/dQw4w9WgXcQ?t=1m5s"), "https://www.youtube.com/watch?v=dQw4w9WgXcQ&start=65");
      assert_eq!(normalise("https://m.youtube.com/watch?v=dQw4w9WgXcQ"), "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
      assert_eq!(normalise("https://youtube.com/shorts/dQw4w9WgXcQ"), "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
      assert_eq!(normalise("https://x.com/a/status/1"), "https://twitter.com/a/status/1");
      assert_eq!(normalise("https://www.tiktok.com/@a/video/1?x=1"), "https://www.tiktok.com/@a/video/1?x=1&enable_tiktok_webview=true");
      assert_eq!(normalise("https://example.com/?x.com"), "https://example.com/?x.com");
   }

   #[test]
   fn lists_missing_and_removable() {
      let content = "https://x.com/a/status/1 https://b.example/y https://c.example/z";
      let embedded = vec!["https://twitter.com/a/status/1".to_owned()];
      assert_eq!(missing(content, &embedded, 5), ["https://b.example/y", "https://c.example/z"]);
      assert_eq!(missing(content, &embedded, 1), ["https://b.example/y"]);
      let shown = vec![Some("https://twitter.com/a/status/1".to_owned()), None, Some("https://other.example".to_owned())];
      assert_eq!(removable(content, &shown), [0]);
   }
}
