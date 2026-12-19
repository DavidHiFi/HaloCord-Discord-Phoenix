//! Which file endings get swapped for one Discord can preview.

/// Each ending Discord can preview, with the endings that become it.
const MAP: [(&str, &[&str]); 7] = [
   ("ogg", &["ogv", "oga", "ogx", "ogm", "spx", "aac", "wma"]),
   ("jpg", &[
      "jpe", "jif", "jfi", "pjpeg", "pjp", "bmp", "tiff", "tif",
   ]),
   ("svg", &["svgz", "ai", "eps"]),
   ("mp4", &[
      "m4v", "m4r", "m4p", "avi", "mkv", "wmv", "flv", "3gp",
   ]),
   ("m4a", &["m4b", "aiff"]),
   ("mov", &["movie", "qt", "asf", "rm", "rmvb"]),
   ("png", &["ico", "cur"]),
];

/// Extra swaps written as `.webp=.png, heic=jpg`.
pub fn extra(text: &str) -> Vec<(String, String)> {
   text
      .split([',', ';', '\n'])
      .filter_map(|pair| {
         let (from, to) = pair.split_once('=')?;
         let clean = |ext: &str| ext.trim().trim_start_matches('.').to_ascii_lowercase();
         let (from, to) = (clean(from), clean(to));
         (!from.is_empty()
            && !to.is_empty()
            && !from.contains(['/', '\\'])
            && !to.contains(['/', '\\']))
         .then_some((from, to))
      })
      .collect()
}

/// The new name for `name`, or `None` when it is fine as it is.
pub fn fixed(name: &str, built_in: bool, extra: &[(String, String)]) -> Option<String> {
   let (stem, ext) = name.rsplit_once('.')?;
   if stem.to_ascii_lowercase().ends_with(".tar")
      && !ext.is_empty()
      && ext.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
   {
      return None;
   }
   let ext = ext.to_ascii_lowercase();
   let target = extra
      .iter()
      .find(|(from, _)| *from == ext)
      .map(|(_, to)| to.clone())
      .or_else(|| {
         built_in.then(|| {
            MAP.iter()
               .find(|(_, from)| from.contains(&ext.as_str()))
               .map(|(to, _)| (*to).to_owned())
         })?
      })?;
   (target != ext).then(|| format!("{stem}.{target}"))
}

/// Only update the display name after the upload key confirms the same swap.
pub fn confirmed_name(
   name: &str,
   uploaded: &str,
   built_in: bool,
   extra: &[(String, String)],
) -> Option<String> {
   let new = fixed(name, built_in, extra)?;
   (uploaded.rsplit('/').next() == Some(new.as_str())).then_some(new)
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn swaps_known_endings() {
      assert_eq!(fixed("clip.mkv", true, &[]).as_deref(), Some("clip.mp4"));
      assert_eq!(fixed("Shot.BMP", true, &[]).as_deref(), Some("Shot.jpg"));
      assert_eq!(fixed("song.aac", true, &[]).as_deref(), Some("song.ogg"));
      assert_eq!(fixed("photo.png", true, &[]), None);
      assert_eq!(fixed("noext", true, &[]), None);
      assert_eq!(fixed("backup.tar.gz", true, &[]), None);
      assert_eq!(fixed("clip.mkv", false, &[]), None);
   }

   #[test]
   fn extra_swaps_win() {
      let more = extra(".webp=.png, heic = JPG ; bad, a/b=c");
      assert_eq!(more, vec![
         ("webp".into(), "png".into()),
         ("heic".into(), "jpg".into())
      ]);
      assert_eq!(fixed("a.WEBP", true, &more).as_deref(), Some("a.png"));
      assert_eq!(
         fixed("a.mkv", true, &[("mkv".into(), "webm".into())]).as_deref(),
         Some("a.webm")
      );
   }

   #[test]
   fn preserves_compound_tar_suffixes() {
      let more = extra("lz4=zip, custom_archive=zip, mkv=webm");
      assert_eq!(fixed("backup.tar.lz4", true, &more), None);
      assert_eq!(fixed("backup.tar.custom_archive", true, &more), None);
      assert_eq!(fixed("backup.TAR.MKV", true, &more), None);
      assert_eq!(
         fixed("backup.tar.copy.mkv", true, &more).as_deref(),
         Some("backup.tar.copy.webm")
      );
   }

   #[test]
   fn follows_only_confirmed_uploads() {
      assert_eq!(
         confirmed_name("clip.v2.mkv", "uploads/123/clip.v2.mp4", true, &[]).as_deref(),
         Some("clip.v2.mp4")
      );
      assert_eq!(confirmed_name("clip.mkv", "uploads/123/clip.mkv", true, &[]), None);
      assert_eq!(confirmed_name("clip.mkv", "uploads/123/other.mp4", true, &[]), None);
      assert_eq!(confirmed_name("clip.mkv", "uploads/123/", true, &[]), None);
      let more = extra("mkv=webm");
      assert_eq!(
         confirmed_name("clip.mkv", "uploads/123/clip.webm", false, &more).as_deref(),
         Some("clip.webm")
      );
   }
}
