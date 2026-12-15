//! Meter math for Voice VU Meters: how full a bar is, how it falls, how long a peak holds, and
//! the small picture drawn beside a name. Kept to std so it runs under plain `rustc --test`.

/// How much of the bar is left after 20 ms with no louder sound, as Kurtcord's meter fell.
pub const FALL: f32 = 0.86;
/// How long a peak mark stays put before it falls.
pub const PEAK_HOLD_MS: u64 = 1500;
/// How fast a peak mark falls once its hold ends, as the original did.
pub const PEAK_FALL_DB_PER_S: f32 = 12.0;
/// The quietest and loudest floors the original's slider offered.
pub const FLOOR_RANGE: (f64, f64) = (-80.0, -20.0);
/// Steps a bar is cut into when deciding whether it needs drawing again.
pub const BUCKETS: f32 = 24.0;

/// Where a sound sits on a bar that starts at `floor` dB and ends at 0 dB, from 0 to 1.
#[must_use]
pub fn fraction(db: f32, floor: f32) -> f32 {
   if !db.is_finite() || floor >= 0.0 {
      return 0.0;
   }
   ((db - floor) / -floor).clamp(0.0, 1.0)
}

/// The floor setting, kept inside the range the meter can draw.
#[must_use]
#[expect(clippy::cast_possible_truncation, reason = "clamped to a small range first")]
pub fn floor(setting: f64) -> f32 {
   let (low, high) = FLOOR_RANGE;
   if setting.is_finite() { setting.clamp(low, high) as f32 } else { -60.0 }
}

/// One channel's bar: where it is now, its peak and when that peak was set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Meter {
   pub level:   f32,
   pub peak:    f32,
   pub peak_db: f32,
   peak_at:     u64,
   seen:        u64,
}

impl Meter {
   /// Moves the bar to a new reading of `db`, `now` in milliseconds. A louder sound jumps the bar
   /// up at once; a quieter one lets it fall at `FALL` per 20 ms. The peak holds for
   /// `PEAK_HOLD_MS`, then falls at `PEAK_FALL_DB_PER_S`.
   pub fn step(&mut self, db: f32, floor: f32, now: u64) {
      let target = fraction(db, floor);
      let elapsed = if self.seen == 0 { 0 } else { now.saturating_sub(self.seen) };
      self.seen = now;
      #[expect(clippy::cast_precision_loss, reason = "a gap between frames is small")]
      let elapsed = elapsed as f32;
      self.level = target.max(self.level * FALL.powf(elapsed / 20.0));
      if self.level >= self.peak {
         self.peak = self.level;
         self.peak_db = if db.is_finite() { db.max(floor) } else { floor };
         self.peak_at = now;
      } else if now.saturating_sub(self.peak_at) > PEAK_HOLD_MS {
         let fall = PEAK_FALL_DB_PER_S * elapsed / 1000.0;
         self.peak = (self.peak - fall / -floor).max(self.level);
         self.peak_db = (self.peak_db - fall).max(floor);
      }
   }

   /// Clears the peak so it starts again from the bar.
   pub const fn reset_peak(&mut self) {
      self.peak = self.level;
      self.peak_db = -100.0;
      self.peak_at = 0;
   }

   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 24")]
   fn bucket(&self) -> (u8, u8) {
      ((self.level * BUCKETS) as u8, (self.peak * BUCKETS) as u8)
   }
}

/// A person's left and right bars. Mono sound moves both, as the original showed it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pair {
   pub left:  Meter,
   pub right: Meter,
}

impl Pair {
   pub fn step(&mut self, left_db: f32, right_db: Option<f32>, floor: f32, now: u64) {
      self.left.step(left_db, floor, now);
      self.right.step(right_db.unwrap_or(left_db), floor, now);
   }

   pub const fn reset_peak(&mut self) {
      self.left.reset_peak();
      self.right.reset_peak();
   }

   /// The louder side's bar.
   #[must_use]
   pub const fn level(&self) -> f32 {
      self.left.level.max(self.right.level)
   }

   /// The louder side's peak in dB.
   #[must_use]
   pub const fn peak_db(&self) -> f32 {
      self.left.peak_db.max(self.right.peak_db)
   }

   /// A coarse step for both bars and peaks, so a name is drawn again only when it would look
   /// different.
   #[must_use]
   pub fn bucket(&self) -> [u8; 4] {
      let (left, left_peak) = self.left.bucket();
      let (right, right_peak) = self.right.bucket();
      [left, left_peak, right, right_peak]
   }
}

/// A peak as text, like `-12 dB`.
#[must_use]
#[expect(clippy::cast_possible_truncation, reason = "rounded dB")]
pub fn db_text(db: f32) -> String {
   if !db.is_finite() || db <= -99.0 {
      return "quiet".to_owned();
   }
   format!("{} dB", db.round() as i32)
}

/// Green up to 70%, orange to 90%, red above, like the original meter.
#[must_use]
pub fn color(at: f32) -> u32 {
   if at >= 0.9 {
      0xFFF2_3F43
   } else if at >= 0.7 {
      0xFFF0_B232
   } else {
      0xFF23_A55A
   }
}

/// Left bar on top, right bar below, a divider between them and a thin mark at each peak, drawn
/// in one colour as Discord fills a mark. `width` is in tenths of the glyph height, so 30 is
/// three times as wide as tall.
#[must_use]
pub fn svg(pair: &Pair, peak: bool, width: u32) -> String {
   let width = width.clamp(10, 60);
   #[expect(clippy::cast_precision_loss, reason = "small")]
   let span = width as f32;
   let mut art = format!(
      r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} 10"><rect x="0" y="4.75" width="{width}" height="0.5" fill="black" fill-opacity="0.6"/>"#
   );
   for (meter, top) in [(&pair.left, 1.0_f32), (&pair.right, 5.75)] {
      art.push_str(&format!(
         r#"<rect x="0" y="{top}" width="{width}" height="3.25" rx="1" fill="black" fill-opacity="0.25"/><rect x="0" y="{top}" width="{filled:.1}" height="3.25" rx="1" fill="black"/>"#,
         filled = meter.level.clamp(0.0, 1.0) * span,
      ));
      if peak && meter.peak > 0.02 {
         let x = (meter.peak.clamp(0.0, 1.0) * span).clamp(0.5, span - 0.5);
         art.push_str(&format!(
            r#"<rect x="{left:.1}" y="{top}" width="1" height="3.25" fill="black"/>"#,
            left = x - 0.5,
         ));
      }
   }
   art.push_str("</svg>");
   art
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn fraction_maps_floor_to_zero_and_zero_to_one() {
      assert!((fraction(-60.0, -60.0)).abs() < f32::EPSILON);
      assert!((fraction(0.0, -60.0) - 1.0).abs() < f32::EPSILON);
      assert!((fraction(-30.0, -60.0) - 0.5).abs() < 1e-6);
      assert!((fraction(-100.0, -60.0)).abs() < f32::EPSILON);
      assert!((fraction(f32::NAN, -60.0)).abs() < f32::EPSILON);
   }

   #[test]
   fn floor_stays_in_the_original_range() {
      assert!((floor(-200.0) + 80.0).abs() < f32::EPSILON);
      assert!((floor(0.0) + 20.0).abs() < f32::EPSILON);
      assert!((floor(f64::NAN) + 60.0).abs() < f32::EPSILON);
   }

   #[test]
   fn bar_jumps_up_and_falls_slowly() {
      let mut meter = Meter::default();
      meter.step(0.0, -60.0, 1000);
      assert!((meter.level - 1.0).abs() < f32::EPSILON);
      meter.step(-100.0, -60.0, 1020);
      assert!((meter.level - FALL).abs() < 1e-5);
      meter.step(-100.0, -60.0, 1060);
      assert!((meter.level - FALL.powi(3)).abs() < 1e-5);
   }

   #[test]
   fn peak_holds_then_falls_at_12_db_a_second() {
      let mut meter = Meter::default();
      meter.step(-6.0, -60.0, 1000);
      let top = meter.peak;
      meter.step(-100.0, -60.0, 2000);
      assert!((meter.peak - top).abs() < f32::EPSILON, "held for 1.5 s");
      meter.step(-100.0, -60.0, 2600);
      assert!((meter.peak_db + 13.2).abs() < 1e-3, "fell 7.2 dB over 0.6 s");
      assert!((meter.peak - (top - 7.2 / 60.0)).abs() < 1e-5);
   }

   #[test]
   fn reset_peak_drops_to_bar() {
      let mut pair = Pair::default();
      pair.step(-6.0, None, -60.0, 1000);
      pair.step(-100.0, None, -60.0, 1100);
      pair.reset_peak();
      assert!((pair.left.peak - pair.left.level).abs() < f32::EPSILON);
      assert_eq!(db_text(pair.peak_db()), "quiet");
   }

   #[test]
   fn mono_moves_both_bars_and_stereo_moves_each() {
      let mut mono = Pair::default();
      mono.step(-20.0, None, -60.0, 1000);
      assert!((mono.left.level - mono.right.level).abs() < f32::EPSILON);
      let mut stereo = Pair::default();
      stereo.step(-6.0, Some(-100.0), -60.0, 1000);
      assert!(stereo.left.level > 0.8);
      assert!(stereo.right.level.abs() < f32::EPSILON);
   }

   #[test]
   fn buckets_only_change_on_visible_steps() {
      let mut a = Pair::default();
      a.step(-31.0, None, -60.0, 1000);
      let mut b = Pair::default();
      b.step(-31.1, None, -60.0, 1000);
      assert_eq!(a.bucket(), b.bucket());
   }

   #[test]
   fn colors_follow_loudness() {
      assert_eq!(color(0.2), 0xFF23_A55A);
      assert_eq!(color(0.8), 0xFFF0_B232);
      assert_eq!(color(0.95), 0xFFF2_3F43);
   }

   #[test]
   fn svg_draws_two_bars_a_divider_and_peaks() {
      let mut pair = Pair::default();
      pair.step(-30.0, Some(-6.0), -60.0, 1000);
      let art = svg(&pair, true, 30);
      assert!(art.starts_with("<svg"));
      assert!(art.contains(r#"y="4.75""#), "divider");
      assert!(art.contains(r#"width="15.0""#), "left bar half full");
      assert_eq!(art.matches(r#"width="1""#).count(), 2, "one peak mark per bar");
      assert_eq!(svg(&pair, false, 30).matches(r#"width="1""#).count(), 0);
   }

   #[test]
   fn db_text_rounds() {
      assert_eq!(db_text(-12.4), "-12 dB");
      assert_eq!(db_text(-100.0), "quiet");
   }
}
