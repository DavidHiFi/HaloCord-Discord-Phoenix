//! The wheel speed setting turned into Sunbird's `viewer-zoom-speed` switch.

/// Vencord's `zoomSpeed` that leaves Discord's own speed alone.
const PLAIN: f64 = 0.5;

/// The switch's name, or `None` when Discord's own speed and direction are asked for.
#[must_use]
pub fn speed_switch(speed: f64, wheel_up_zooms_in: bool) -> Option<String> {
   let speed = if speed.is_finite() { speed.clamp(0.1, 5.0) } else { PLAIN };
   let percent = (speed / PLAIN * 100.0).round() as i32;
   let percent = if wheel_up_zooms_in { percent } else { -percent };
   (percent != 100).then(|| format!("viewer-zoom-speed-{percent}"))
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn the_defaults_take_no_switch() {
      assert_eq!(speed_switch(0.5, true), None);
      assert_eq!(speed_switch(f64::NAN, true), None);
   }

   #[test]
   fn speed_and_direction_make_the_name() {
      assert_eq!(speed_switch(1.0, true).as_deref(), Some("viewer-zoom-speed-200"));
      assert_eq!(speed_switch(0.5, false).as_deref(), Some("viewer-zoom-speed--100"));
      assert_eq!(speed_switch(50.0, true).as_deref(), Some("viewer-zoom-speed-1000"));
      assert_eq!(speed_switch(0.0, true).as_deref(), Some("viewer-zoom-speed-20"));
   }
}
