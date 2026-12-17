//! Meter math for Voice VU Meters: how full a bar is, how it falls, how long a peak holds, and
//! the small picture drawn beside a name. Kept to std so it runs under plain `rustc --test`.

use std::fmt::Write as _;

/// How quickly a bar follows a louder sound, in milliseconds.
pub const ATTACK_MS: f32 = 25.0;
/// How quickly a bar falls after a quieter sound, in milliseconds.
pub const RELEASE_MS: f32 = 120.0;
/// How long a peak mark stays put before it falls.
pub const PEAK_HOLD_MS: u64 = 1500;
/// How fast a peak mark falls once its hold ends, as the original did.
pub const PEAK_FALL_DB_PER_S: f32 = 12.0;
/// The quietest and loudest floors the original's slider offered.
pub const FLOOR_RANGE: (f64, f64) = (-80.0, -20.0);
/// How tall the meter is in its own drawing units.
const HEIGHT: f32 = 18.0;
/// Steps a bar is cut into when deciding whether it needs drawing again.
const BUCKETS: f32 = 24.0;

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
   pub level: f32,
   pub peak:  f32,
   peak_at:   u64,
   seen:      u64,
}

impl Meter {
   /// Moves the bar to a new reading of `db`, `now` in milliseconds. The first reading shows at
   /// once; later ones ease in over `ATTACK_MS` or out over `RELEASE_MS`. The peak follows the
   /// loudest reading, holds for `PEAK_HOLD_MS`, then falls at `PEAK_FALL_DB_PER_S`.
   #[expect(clippy::cast_precision_loss, reason = "gaps between frames are small")]
   pub fn step(&mut self, db: f32, floor: f32, now: u64) {
      let target = fraction(db, floor);
      let before = if self.seen == 0 { now } else { self.seen };
      self.level = if self.seen == 0 {
         target
      } else {
         let tau = if target >= self.level { ATTACK_MS } else { RELEASE_MS };
         let elapsed = now.saturating_sub(before) as f32;
         (self.level - target).mul_add((-elapsed / tau).exp(), target)
      };
      self.seen = now;
      if target >= self.peak {
         self.peak = target;
         self.peak_at = now;
      } else {
         let held_until = self.peak_at + PEAK_HOLD_MS;
         let falling = now.saturating_sub(before.max(held_until)) as f32;
         let fall = PEAK_FALL_DB_PER_S * falling / (1000.0 * -floor);
         self.peak = (self.peak - fall).max(self.level);
      }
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

   /// The louder side's bar.
   #[must_use]
   pub const fn level(&self) -> f32 {
      self.left.level.max(self.right.level)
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

/// The original bar's gradient, from its foot to its top.
const GRADIENT: [(f32, [u8; 3]); 4] = [
   (0.0, [0x22, 0xC5, 0x5D]),
   (0.5, [0x22, 0xC5, 0x5D]),
   (0.75, [0xEA, 0xB3, 0x08]),
   (1.0, [0xEF, 0x44, 0x44]),
];

/// The original gradient's colour at a level. Sunbird fills a mark with one colour, so the whole
/// meter takes the colour its bar has reached.
#[must_use]
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 255")]
pub fn color(level: f32) -> u32 {
   let level = level.clamp(0.0, 1.0);
   let top = GRADIENT.iter().position(|(stop, _)| level <= *stop).unwrap_or(3).max(1);
   let ((low, from), (high, to)) = (GRADIENT[top - 1], GRADIENT[top]);
   let along = (level - low) / (high - low);
   from.iter().zip(to).fold(0xFF, |argb, (&from, to)| {
      let (from, to) = (f32::from(from), f32::from(to));
      argb << 8 | (to - from).mul_add(along, from).round() as u32
   })
}

/// The original meter on an 18 by 18 square: two bars 4 wide, 2 apart, with a thin divider in the
/// gap, a faint track behind each bar and a line 2 high at each peak.
#[must_use]
pub fn svg(pair: &Pair, peak: bool) -> String {
   let mut art = String::from(
      r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18"><rect x="8.5" width="1" height="18" fill="black" fill-opacity="0.6"/>"#,
   );
   for (meter, x) in [(&pair.left, 4), (&pair.right, 10)] {
      let filled = meter.level.clamp(0.0, 1.0) * HEIGHT;
      let _ = write!(
         art,
         r#"<rect x="{x}" width="4" height="18" fill="black" fill-opacity="0.25"/><rect x="{x}" y="{top:.1}" width="4" height="{filled:.1}" fill="black"/>"#,
         top = HEIGHT - filled,
      );
      if peak && meter.peak > 0.0 {
         let top = meter.peak.clamp(0.0, 1.0).mul_add(-HEIGHT, HEIGHT).min(HEIGHT - 2.0);
         let _ = write!(art, r#"<rect x="{x}" y="{top:.1}" width="4" height="2" fill="black"/>"#);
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
   fn bar_starts_at_the_sound_then_eases_up_and_down() {
      let mut meter = Meter::default();
      meter.step(-30.0, -60.0, 1000);
      assert!((meter.level - 0.5).abs() < 1e-6, "first reading shows at once");
      meter.step(0.0, -60.0, 1025);
      assert!((meter.level - (1.0 - 0.5 / std::f32::consts::E)).abs() < 1e-5, "one attack step");
      let loud = meter.level;
      meter.step(-100.0, -60.0, 1145);
      assert!((meter.level - loud / std::f32::consts::E).abs() < 1e-5, "one release step");
   }

   #[test]
   fn peak_holds_then_falls_at_12_db_a_second() {
      let mut meter = Meter::default();
      meter.step(-6.0, -60.0, 1000);
      let top = meter.peak;
      meter.step(-100.0, -60.0, 2000);
      assert!((meter.peak - top).abs() < f32::EPSILON, "held for 1.5 s");
      meter.step(-100.0, -60.0, 2600);
      assert!((meter.peak - (top - 1.2 / 60.0)).abs() < 1e-5, "only the 0.1 s after the hold counts");
      meter.step(-100.0, -60.0, 3600);
      assert!((meter.peak - (top - 13.2 / 60.0)).abs() < 1e-5, "then 12 dB a second");
   }

   #[test]
   fn peak_never_drops_below_the_bar() {
      let mut meter = Meter::default();
      for tick in 0..400_u64 {
         let db = if tick % 90 < 20 { -5.0 } else { -40.0 };
         meter.step(db, -60.0, 1000 + tick * 33);
         assert!(meter.peak >= meter.level);
      }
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
   fn colors_follow_the_original_gradient() {
      assert_eq!(color(0.0), 0xFF22_C55D);
      assert_eq!(color(0.5), 0xFF22_C55D);
      assert_eq!(color(0.75), 0xFFEA_B308);
      assert_eq!(color(1.0), 0xFFEF_4444);
      assert_eq!(color(0.625), 0xFF86_BC33);
   }

   #[test]
   fn svg_draws_two_upright_bars_a_divider_and_peaks() {
      let mut pair = Pair::default();
      pair.step(-30.0, Some(-6.0), -60.0, 1000);
      let art = svg(&pair, true);
      assert!(art.contains(r#"viewBox="0 0 18 18""#), "square, as Sunbird draws marks");
      assert!(art.contains(r#"x="8.5" width="1""#), "divider");
      assert!(art.contains(r#"x="4" y="9.0" width="4" height="9.0""#), "left bar half full");
      assert_eq!(art.matches(r#"height="2""#).count(), 2, "one peak line per bar");
      assert_eq!(svg(&pair, false).matches(r#"height="2""#).count(), 0);
   }
}
