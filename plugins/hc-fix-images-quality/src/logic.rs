//! What a picture's URL becomes, as plain text in and out.

/// What the plugin's settings say.
pub struct Limits {
   /// Load every picture at its full size.
   pub full_resolution: bool,
   /// The most pixels (width times height) a picture in chat may have.
   pub max_pixels:      f64,
   /// Keep GIFs playing even where Discord pauses them.
   pub always_play_gifs: bool,
}

/// The hosts Discord serves pictures from, and the one that serves them at
/// their original size.
const MEDIA_HOST: &str = "media.discordapp.net";
const CDN_HOST: &str = "cdn.discordapp.com";

/// `url` rewritten to load a sharper or smaller picture, or `None` when it
/// stays as it is.
#[must_use]
pub fn rewrite(url: &str, limits: &Limits) -> Option<String> {
   let (base, query) = url.split_once('?').unwrap_or((url, ""));
   let (scheme, rest) = base.split_once("://")?;
   if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
      return None;
   }
   let (host, path) = rest.split_once('/')?;
   if !path.starts_with("attachments/") {
      return None;
   }
   let pairs = query
      .split('&')
      .filter(|pair| !pair.is_empty())
      .map(|pair| {
         pair.split_once('=')
            .map_or((pair.to_owned(), String::new()), |(key, value)| {
               (key.to_owned(), value.to_owned())
            })
      })
      .collect::<Vec<_>>();
   let mut host = host.to_owned();
   let mut changed = false;

   let (mut width, mut height) = (None, None);
   let mut kept = Vec::with_capacity(pairs.len() + 2);
   for (key, value) in pairs {
      match key.as_str() {
         "width" => width = value.parse::<f64>().ok(),
         "height" => height = value.parse::<f64>().ok(),
         _ => kept.push((key, value)),
      }
   }
   if limits.full_resolution {
      changed |= width.is_some() || height.is_some();
      if host == MEDIA_HOST {
         host = CDN_HOST.to_owned();
         changed = true;
      }
   } else if let (Some(w), Some(h)) = (width, height) {
      let pixels = w * h;
      if pixels > limits.max_pixels && pixels > 0.0 && limits.max_pixels > 0.0 {
         let scale = (pixels / limits.max_pixels).sqrt();
         kept.push(("width".to_owned(), number((w / scale).round())));
         kept.push(("height".to_owned(), number((h / scale).round())));
         changed = true;
      } else {
         kept.push(("width".to_owned(), number(w)));
         kept.push(("height".to_owned(), number(h)));
      }
   } else {
      if let Some(w) = width {
         kept.push(("width".to_owned(), number(w)));
      }
      if let Some(h) = height {
         kept.push(("height".to_owned(), number(h)));
      }
   }

   if limits.always_play_gifs && base.to_ascii_lowercase().ends_with(".gif") {
      let animated = kept.iter_mut().find(|(key, _)| key == "animated");
      match animated {
         Some((_, value)) if value != "true" => {
            *value = "true".to_owned();
            changed = true;
         },
         None => {
            kept.push(("animated".to_owned(), "true".to_owned()));
            changed = true;
         },
         Some(_) => {},
      }
   }

   if !changed {
      return None;
   }
   let query = kept
      .iter()
      .map(|(key, value)| {
         if value.is_empty() {
            key.clone()
         } else {
            format!("{key}={value}")
         }
      })
      .collect::<Vec<_>>()
      .join("&");
   let base = format!("{scheme}://{host}/{path}");
   Some(if query.is_empty() {
      base
   } else {
      format!("{base}?{query}")
   })
}

/// A parsed number the way it was written: no trailing `.0`.
fn number(value: f64) -> String {
   if value.fract() == 0.0 {
      format!("{value:.0}")
   } else {
      format!("{value}")
   }
}

#[cfg(test)]
mod tests {
   use super::{
      Limits,
      rewrite,
   };

   const DEFAULTS: Limits = Limits {
      full_resolution:  false,
      max_pixels:       2_400_000.0,
      always_play_gifs: false,
   };

   #[test]
   fn links_that_are_not_pictures_of_attachments_stay() {
      for url in [
         "https://example.com/attachments/1/2/a.png",
         "https://cdn.discordapp.com/avatars/1/2.png",
         "icons/logo.svg",
         "not a url",
      ] {
         assert_eq!(rewrite(url, &DEFAULTS), None, "{url}");
      }
   }

   #[test]
   fn a_picture_under_the_limit_keeps_its_size() {
      let url = "https://cdn.discordapp.com/attachments/1/2/a.png?width=800&height=600";
      assert_eq!(rewrite(url, &DEFAULTS), None);
   }

   #[test]
   fn a_big_picture_is_scaled_down_to_the_limit() {
      let url = "https://cdn.discordapp.com/attachments/1/2/a.png?width=4000&height=3000&ex=1";
      let out = rewrite(url, &DEFAULTS).expect("over the limit");
      // 12,000,000 pixels is five times the limit, so each side is divided by sqrt(5).
      assert!(out.contains("width=1789"), "{out}");
      assert!(out.contains("height=1342"), "{out}");
      assert!(out.contains("ex=1"), "{out}");
   }

   #[test]
   fn full_resolution_drops_the_size_and_asks_the_cdn() {
      let url = "https://media.discordapp.net/attachments/1/2/a.png?width=400&height=300";
      let limits = Limits {
         full_resolution: true,
         ..DEFAULTS
      };
      assert_eq!(
         rewrite(url, &limits),
         Some("https://cdn.discordapp.com/attachments/1/2/a.png".to_owned())
      );
   }

   #[test]
   fn playing_gifs_marks_them_animated() {
      let url = "https://cdn.discordapp.com/attachments/1/2/a.gif?ex=1";
      let limits = Limits {
         always_play_gifs: true,
         ..DEFAULTS
      };
      assert_eq!(
         rewrite(url, &limits),
         Some("https://cdn.discordapp.com/attachments/1/2/a.gif?ex=1&animated=true".to_owned())
      );
      let already = "https://cdn.discordapp.com/attachments/1/2/a.gif?animated=true";
      assert_eq!(rewrite(already, &limits), None);
   }

   #[test]
   fn a_size_with_one_side_only_is_kept_as_written() {
      let url = "https://cdn.discordapp.com/attachments/1/2/a.png?width=400";
      assert_eq!(rewrite(url, &DEFAULTS), None);
   }
}
