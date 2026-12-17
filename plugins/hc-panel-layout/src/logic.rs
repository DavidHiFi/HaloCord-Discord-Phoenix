//! Turning PanelLayout's settings into the account row layout, free of Discord.

/// `#rrggbb` or `#rgb` with an opacity from 0 to 100, as 0xAARRGGBB.
pub fn argb(hex: &str, opacity: f64) -> Option<u32> {
   let digits = hex.trim().strip_prefix('#')?;
   let rgb = match digits.len() {
      6 => u32::from_str_radix(digits, 16).ok()?,
      3 => {
         let short = u32::from_str_radix(digits, 16).ok()?;
         let (r, g, b) = ((short >> 8) & 0xF, (short >> 4) & 0xF, short & 0xF);
         ((r * 0x11) << 16) | ((g * 0x11) << 8) | (b * 0x11)
      },
      _ => return None,
   };
   let alpha = (opacity.clamp(0.0, 100.0) / 100.0 * 255.0).round() as u32;
   Some((alpha << 24) | rgb)
}

/// Plugin names from a comma or newline separated list, without blanks.
pub fn names(text: &str) -> Vec<String> {
   text.split([',', '\n']).map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned).collect()
}

/// Whether a layout puts the buttons above the account card.
pub fn above(layout: &str) -> Option<bool> {
   match layout {
      "default" => Some(false),
      "all_top" | "split_row" | "split_grid2" | "split_grid3" | "split_grid4" => Some(true),
      _ => None,
   }
}

/// The corner radius a button style draws, in pixels, when it sets one.
pub fn radius(style: &str) -> Option<f32> {
   match style {
      "pill" => Some(48.0),
      "square" => Some(2.0),
      "filled" | "outlined" | "outlineold" => Some(8.0),
      _ => None,
   }
}

/// Whether a button style paints a fill behind each button.
pub fn filled(style: &str) -> bool {
   matches!(style, "filled" | "pill" | "square")
}

/// Whether a hover effect paints a hover colour.
pub fn hovers(effect: &str) -> bool {
   matches!(effect, "glow" | "bright" | "scale")
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn colours_take_their_opacity() {
      assert_eq!(argb("#1e1e2e", 25.0), Some(0x401E_1E2E));
      assert_eq!(argb("#fff", 100.0), Some(0xFFFF_FFFF));
      assert_eq!(argb("#5865f2", 100.0), Some(0xFF58_65F2));
      assert_eq!(argb("var(--x)", 100.0), None);
   }

   #[test]
   fn lists_skip_blanks() {
      assert_eq!(names("a, b,\n,c"), ["a", "b", "c"]);
   }

   #[test]
   fn layouts_and_styles() {
      assert_eq!(above("all_top"), Some(true));
      assert_eq!(above("default"), Some(false));
      assert_eq!(above("grid2"), None);
      assert_eq!(radius("pill"), Some(48.0));
      assert!(filled("filled"));
      assert!(!filled("outlined"));
      assert!(hovers("glow"));
      assert!(!hovers("none"));
   }
}
