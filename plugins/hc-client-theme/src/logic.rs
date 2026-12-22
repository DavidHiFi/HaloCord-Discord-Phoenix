//! Turning one colour into a set of Discord's background colours.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb {
   pub r: u8,
   pub g: u8,
   pub b: u8,
}

impl Rgb {
   /// `#rrggbb`, `rrggbb` or `#rgb`.
   #[must_use]
   pub fn parse(text: &str) -> Option<Self> {
      let hex = text.trim().trim_start_matches('#');
      let digits: Vec<u8> = hex.chars().map(|ch| ch.to_digit(16).and_then(|digit| u8::try_from(digit).ok())).collect::<Option<_>>()?;
      match digits.as_slice() {
         [r, g, b] => Some(Self { r: r * 17, g: g * 17, b: b * 17 }),
         [r1, r2, g1, g2, b1, b2] => Some(Self { r: r1 * 16 + r2, g: g1 * 16 + g2, b: b1 * 16 + b2 }),
         _ => None,
      }
   }

   #[must_use]
   pub fn hex(self) -> String {
      format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
   }

   /// Perceived brightness from 0 to 1.
   #[must_use]
   pub fn brightness(self) -> f64 {
      (0.299 * f64::from(self.r) + 0.587 * f64::from(self.g) + 0.114 * f64::from(self.b)) / 255.0
   }

   /// This colour moved `amount` (0 to 1) of the way to `other`.
   #[must_use]
   pub fn mix(self, other: Self, amount: f64) -> Self {
      let amount = amount.clamp(0.0, 1.0);
      let channel = |from: u8, to: u8| {
         let value = f64::from(from) + (f64::from(to) - f64::from(from)) * amount;
         #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to a byte first")]
         let byte = value.round().clamp(0.0, 255.0) as u8;
         byte
      };
      Self { r: channel(self.r, other.r), g: channel(self.g, other.g), b: channel(self.b, other.b) }
   }
}

const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };
const WHITE: Rgb = Rgb { r: 255, g: 255, b: 255 };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
   Auto,
   Dark,
   Light,
}

pub struct Wanted {
   pub mode:     Mode,
   /// 0 to 100: how far the shades step apart.
   pub contrast: f64,
   pub text:     bool,
   pub accent:   bool,
}

/// Whether `base` gets a dark set of shades.
#[must_use]
pub fn dark(base: Rgb, mode: Mode) -> bool {
   match mode {
      Mode::Auto => base.brightness() < 0.5,
      Mode::Dark => true,
      Mode::Light => false,
   }
}

/// The theme CSS for `base`.
#[must_use]
pub fn css(base: Rgb, wanted: &Wanted) -> String {
   let dark = dark(base, wanted.mode);
   let step = (wanted.contrast.clamp(0.0, 100.0) / 100.0) * 0.12;
   let toward = if dark { BLACK } else { WHITE };
   let away = if dark { WHITE } else { BLACK };
   let shade = |level: f64| base.mix(toward, step * level).hex();
   let mut lines = vec![
      ("--background-primary", shade(0.0)),
      ("--background-secondary", shade(1.0)),
      ("--background-tertiary", shade(2.0)),
      ("--background-floating", shade(2.5)),
      ("--channeltextarea-background", base.mix(away, step).hex()),
      ("--background-modifier-hover", base.mix(away, step * 0.8).hex()),
      ("--background-modifier-accent", base.mix(away, step * 1.5).hex()),
   ];
   if wanted.text {
      let text = if dark { base.mix(WHITE, 0.92) } else { base.mix(BLACK, 0.88) };
      let muted = if dark { base.mix(WHITE, 0.55) } else { base.mix(BLACK, 0.55) };
      lines.push(("--text-normal", text.hex()));
      lines.push(("--text-muted", muted.hex()));
   }
   if wanted.accent {
      let accent = base.mix(away, 0.45).hex();
      lines.push(("--accent", accent.clone()));
      lines.push(("--brand-experiment", accent));
   }
   let body: String = lines.iter().map(|(name, value)| format!("   {name}: {value};\n")).collect();
   format!("/* Client Theme from HaloCord */\n:root {{\n{body}}}\n")
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn parses() {
      assert_eq!(Rgb::parse("#313338"), Some(Rgb { r: 0x31, g: 0x33, b: 0x38 }));
      assert_eq!(Rgb::parse("fff"), Some(WHITE));
      assert_eq!(Rgb::parse("#12345"), None);
      assert_eq!(Rgb::parse("zzzzzz"), None);
   }

   #[test]
   fn modes() {
      assert!(dark(Rgb::parse("#202020").unwrap(), Mode::Auto));
      assert!(!dark(Rgb::parse("#f0f0f0").unwrap(), Mode::Auto));
      assert!(dark(WHITE, Mode::Dark));
   }

   #[test]
   fn builds_css() {
      let wanted = Wanted { mode: Mode::Auto, contrast: 50.0, text: true, accent: false };
      let css = css(Rgb::parse("#2a1b3d").unwrap(), &wanted);
      assert!(css.contains("--background-primary: #2a1b3d;"));
      assert!(css.contains("--text-normal"));
      assert!(!css.contains("--accent"));
   }

   #[test]
   fn mixes() {
      assert_eq!(BLACK.mix(WHITE, 0.5).hex(), "#808080");
      assert_eq!(BLACK.mix(WHITE, 2.0), WHITE);
   }
}
