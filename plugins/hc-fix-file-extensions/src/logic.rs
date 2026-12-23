/// Returns a replacement filename when Discord recognises the alternate extension.
#[must_use]
pub fn fixed_filename(filename: &str) -> Option<String> {
   let (stem, extension) = filename.rsplit_once('.')?;
   if stem.is_empty() || stem.to_ascii_lowercase().ends_with(".tar") {
      return None;
   }

   let replacement = match extension {
      "ogv" | "oga" | "ogx" | "ogm" | "spx" | "aac" | "wma" => "ogg",
      "jpe" | "jif" | "jfi" | "pjpeg" | "pjp" | "bmp" | "tiff" | "tif" => "jpg",
      "svgz" | "ai" | "eps" => "svg",
      "m4v" | "m4r" | "m4p" | "avi" | "mkv" | "wmv" | "flv" | "3gp" => "mp4",
      "m4b" | "aiff" => "m4a",
      "movie" | "qt" | "asf" | "rm" | "rmvb" => "mov",
      "ico" | "cur" => "png",
      _ => return None,
   };
   Some(format!("{stem}.{replacement}"))
}

#[cfg(test)]
mod tests {
   use super::fixed_filename;

   #[test]
   fn maps_each_extension_group() {
      for (original, fixed) in [
         ("sound.oga", "sound.ogg"),
         ("scan.tiff", "scan.jpg"),
         ("design.svgz", "design.svg"),
         ("cafÃ©.cut.mkv", "cafÃ©.cut.mp4"),
         ("book.m4b", "book.m4a"),
         ("clip.rmvb", "clip.mov"),
         ("cursor.cur", "cursor.png"),
      ] {
         assert_eq!(fixed_filename(original).as_deref(), Some(fixed));
      }
   }

   #[test]
   fn leaves_unmapped_names_and_tar_suffixes_intact() {
      for filename in [
         "", "README", "clip.", "clip.MKV", "clip.mp4", "backup.tar.gz", "backup.tar.mkv",
      ] {
         assert_eq!(fixed_filename(filename), None, "{filename}");
      }
   }
}


#[must_use]
pub fn mapped(name: &str, built_in: bool, rules: &str) -> Option<String> {
   let (stem, suffix) = name.rsplit_once('.')?;
   if stem.is_empty() || stem.to_ascii_lowercase().ends_with(".tar") || suffix.is_empty() {
      return None;
   }
   for rule in rules.split([',', ';', '\n']) {
      let Some((from, to)) = rule.split_once('=') else { continue };
      let from = from.trim().trim_start_matches('.');
      let to = to.trim().trim_start_matches('.');
      if from.eq_ignore_ascii_case(suffix) && (1..=20).contains(&to.len()) && to.bytes().all(|c| c.is_ascii_alphanumeric()) {
         return (to != suffix).then(|| format!("{stem}.{to}"));
      }
   }
   if built_in { fixed_filename(name) } else { None }
}

#[test]
fn custom_swaps_override_defaults_and_cannot_inject_paths() {
   assert_eq!(mapped("clip.mkv", true, ".mkv=.mov").as_deref(), Some("clip.mov"));
   assert_eq!(mapped("a.HEIC", false, ".webp=.png, .heic=.jpg").as_deref(), Some("a.jpg"));
   assert_eq!(mapped("clip.mkv", false, ""), None);
   for s in ["x.TAR.mkv", "a.tar.mkv", "README", ".mkv"] {
      assert_eq!(mapped(s, true, "mkv=mp4"), None);
   }
   assert_eq!(mapped("a.webm", false, "webm=../no"), None);
}
