//! Turning the settings into the layout Sunbird takes, kept in range so
//! Sunbird never refuses it.

/// Sunbird takes at most this many names in each list, each this many bytes.
pub const NAMES_MOST: usize = 64;
pub const NAME_MOST: usize = 64;

/// The owner's old order, from his Panel Layout settings, as the start of each
/// button's label. Labels can change with state ("Fake mute: on"), so each
/// entry only has to match the start. Stereo mode and Stereo guard hold the
/// places of the voice plugin's buttons.
pub const OWNER_ORDER: &str = "Hide game activity, Show game activity, Random voice, Fake user, \
                               Anti move, Stereo mode, Fake mute, Fake deafen, Fake camera, Force \
                               mono, Solo, Off the radar, Mic test, Stop mic test, Stream enhancer, \
                               Panel layout, Stereo guard, Mic spam guard";

/// Names split by commas or new lines, trimmed, blanks dropped, kept within
/// Sunbird's limits.
#[must_use]
pub fn names(text: &str) -> Vec<String> {
   text
      .split([',', '\n', ';'])
      .map(|name| clip(name.trim().chars().filter(|c| !c.is_control()).collect()))
      .filter(|name| !name.is_empty())
      .take(NAMES_MOST)
      .collect()
}

fn clip(mut name: String) -> String {
   if name.len() > NAME_MOST {
      let mut end = NAME_MOST;
      while !name.is_char_boundary(end) {
         end -= 1;
      }
      name.truncate(end);
   }
   name
}

/// A whole number from a number box, clamped to `low..=high`; a blank or
/// broken value gives `fallback`.
#[must_use]
pub fn whole(value: f64, low: u8, high: u8, fallback: u8) -> u8 {
   if value.is_finite() { value.round().clamp(f64::from(low), f64::from(high)) as u8 } else { fallback }
}

/// The ARGB fill from a hex colour and an opacity in percent, or none at 0%
/// or for a colour that is not hex. A colour with its own alpha keeps it,
/// scaled by the opacity.
#[must_use]
pub fn fill(colour: &str, opacity: f64) -> Option<u32> {
   let percent = if opacity.is_finite() { opacity.clamp(0.0, 100.0) } else { 100.0 };
   let digits = colour.trim().strip_prefix('#')?;
   if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
      return None;
   }
   let (rgb, alpha) = match digits.len() {
      3 => {
         let wide: String = digits.chars().flat_map(|c| [c, c]).collect();
         (u32::from_str_radix(&wide, 16).ok()?, 255.0)
      },
      6 => (u32::from_str_radix(digits, 16).ok()?, 255.0),
      8 => {
         let all = u32::from_str_radix(digits, 16).ok()?;
         (all >> 8, f64::from(all & 0xff))
      },
      _ => return None,
   };
   let alpha = (alpha * percent / 100.0).round() as u32;
   (alpha > 0).then_some((alpha << 24) | rgb)
}

/// The sizes, kept so each fits the next: the icon inside the box, the
/// corners at most half the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sizes {
   pub size:    u8,
   pub icon:    u8,
   pub gap:     u8,
   pub padding: u8,
   pub radius:  u8,
}

#[must_use]
pub fn sizes(size: f64, icon: f64, gap: f64, padding: f64, radius: f64) -> Sizes {
   let size = whole(size, 16, 64, 48);
   Sizes {
      size,
      icon: whole(icon, 8, size, 24.min(size)),
      gap: whole(gap, 0, 32, 10),
      padding: whole(padding, 0, 32, 8),
      radius: whole(radius, 0, size / 2, 8.min(size / 2)),
   }
}

/// How wide `per_row` buttons are with their gaps and padding, to tell the
/// user when a row is wider than the channel list.
#[must_use]
pub fn row_width(per_row: u8, sizes: Sizes) -> u32 {
   let count = u32::from(per_row.max(1));
   count * u32::from(sizes.size) + (count - 1) * u32::from(sizes.gap) + 2 * u32::from(sizes.padding)
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn owner_order_names_his_buttons_in_order() {
      let order = names(OWNER_ORDER);
      assert_eq!(order.first().map(String::as_str), Some("Hide game activity"));
      assert_eq!(order.last().map(String::as_str), Some("Mic spam guard"));
      let stereo = order.iter().position(|name| name == "Stereo mode").unwrap();
      let fake = order.iter().position(|name| name == "Fake mute").unwrap();
      assert!(stereo < fake);
      assert!(order.contains(&"Stereo guard".to_owned()));
      assert!(order.len() <= NAMES_MOST);
   }

   #[test]
   fn names_split_trim_and_drop_blanks() {
      assert_eq!(names(" Solo ,\n\nMic test;,"), ["Solo", "Mic test"]);
      assert!(names("").is_empty());
   }

   #[test]
   fn names_stay_within_limits() {
      let long = "é".repeat(40);
      let clipped = names(&long);
      assert!(clipped[0].len() <= NAME_MOST);
      let many = vec!["a"; 100].join(",");
      assert_eq!(names(&many).len(), NAMES_MOST);
   }

   #[test]
   fn fill_from_hex_and_opacity() {
      // The owner's off-state fill: black at 22%.
      assert_eq!(fill("#000000", 22.0), Some(0x3800_0000));
      assert_eq!(fill("#fff", 100.0), Some(0xffff_ffff));
      assert_eq!(fill("#89b4fa80", 100.0), Some(0x8089_b4fa));
      assert_eq!(fill("#000000", 0.0), None);
      assert_eq!(fill("black", 50.0), None);
   }

   #[test]
   fn sizes_fit_inside_each_other() {
      let fine = sizes(48.0, 24.0, 10.0, 8.0, 8.0);
      assert_eq!(fine, Sizes { size: 48, icon: 24, gap: 10, padding: 8, radius: 8 });
      let squeezed = sizes(20.0, 40.0, 99.0, -3.0, 30.0);
      assert_eq!(squeezed, Sizes { size: 20, icon: 20, gap: 32, padding: 0, radius: 10 });
      let broken = sizes(f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN);
      assert_eq!(broken, Sizes { size: 48, icon: 24, gap: 10, padding: 8, radius: 8 });
   }

   #[test]
   fn four_owner_buttons_fit_the_channel_list() {
      let owner = sizes(48.0, 24.0, 10.0, 8.0, 8.0);
      assert_eq!(row_width(4, owner), 238);
      assert_eq!(row_width(0, owner), 64);
   }
}
