#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
   Album,
   Track,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item<'a> {
   pub kind: Kind,
   pub id: &'a str,
}

impl Item<'_> {
   #[must_use]
   pub fn label(self) -> String {
      let kind = match self.kind {
         Kind::Album => "Album",
         Kind::Track => "Track",
      };
      format!("{kind} {}", self.id)
   }

   #[must_use]
   pub fn player_url(self) -> String {
      let path = match self.kind {
         Kind::Album => "albums",
         Kind::Track => "tracks",
      };
      format!("https://embed.tidal.com/{path}/{}?disableAnalytics=true", self.id)
   }
}

/// Reads the album or track ID without carrying over the shared link's parameters.
#[must_use]
pub fn parse(url: &str) -> Option<Item<'_>> {
   let (scheme, rest) = url.split_once("://")?;
   let (host, path) = rest.split_once('/')?;
   if !scheme.eq_ignore_ascii_case("https")
      || !(host.eq_ignore_ascii_case("tidal.com") || host.eq_ignore_ascii_case("www.tidal.com"))
   {
      return None;
   }

   let path = path.split(['?', '#']).next()?.trim_end_matches('/');
   let path = path.strip_prefix("browse/").unwrap_or(path);
   let (kind, id) = path.split_once('/')?;
   if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
      return None;
   }
   let kind = match kind {
      "album" => Kind::Album,
      "track" => Kind::Track,
      _ => return None,
   };
   Some(Item { kind, id })
}

/// Returns unique items in message order and includes any links available only through embeds.
#[must_use]
pub fn items<'a>(text: &'a str, embeds: &'a [String]) -> Vec<Item<'a>> {
   let links = text.split(|c: char| c.is_whitespace() || "<>()[]`|\"'".contains(c));
   let mut items = Vec::new();
   for url in links.chain(embeds.iter().map(String::as_str)) {
      let url = url.trim_end_matches(['.', ',', '!', ';', ':']);
      if let Some(item) = parse(url)
         && !items.contains(&item)
      {
         items.push(item);
      }
   }
   items
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn maps_each_original_path_to_the_player() {
      for prefix in ["", "browse/"] {
         for (kind, expected) in [
            ("album", "https://embed.tidal.com/albums/123?disableAnalytics=true"),
            ("track", "https://embed.tidal.com/tracks/123?disableAnalytics=true"),
         ] {
            let url = format!("https://tidal.com/{prefix}{kind}/123/?ref=private#ignored");
            assert_eq!(parse(&url).unwrap().player_url(), expected);
         }
      }
   }

   #[test]
   fn skips_other_hosts_and_invalid_ids() {
      for url in [
         "http://tidal.com/track/12",
         "https://tidal.com.example.org/track/12",
         "https://tidal.com@evil.example/track/12",
         "https://tidal.com/playlist/12",
         "https://tidal.com/track/１２",
         "https://tidal.com/track/12/34",
         "https://tidal.com/track/12junk",
         "https://tidal.com/track/",
      ] {
         assert_eq!(parse(url), None, "{url}");
      }
   }

   #[test]
   fn finds_plain_and_markdown_links_and_deduplicates_embeds() {
      let text = "[Song](https://tidal.com/browse/track/123) then <https://tidal.com/album/123>.";
      let embeds = [
         "https://tidal.com/track/123?share=1".to_owned(),
         "https://www.tidal.com/album/456".to_owned(),
      ];
      assert_eq!(
         items(text, &embeds).into_iter().map(Item::label).collect::<Vec<_>>(),
         ["Track 123", "Album 123", "Album 456"]
      );
      assert!(items("Nothing here", &[]).is_empty());
   }
}
