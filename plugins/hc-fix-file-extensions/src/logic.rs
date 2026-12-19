/// Returns a replacement filename when Discord recognises the alternate extension.
#[must_use]
pub fn fixed_filename(filename: &str) -> Option<String> {
   let (stem, extension) = filename.rsplit_once('.')?;
   if stem.ends_with(".tar") && extension.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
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
         ("café.cut.mkv", "café.cut.mp4"),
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
