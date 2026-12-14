//! The INI PhoenixStereo reads, built and clamped here, kept free of Sunbird so it tests on the
//! host.

/// The settings as the INI takes them.
pub struct Wanted {
   pub enabled:          bool,
   pub gain_db:          f64,
   pub cbr:              bool,
   pub force_celt:       bool,
   pub music_signal:     bool,
   pub fullband:         bool,
   pub disable_dtx:      bool,
   pub complexity:       f64,
   pub lsb_depth:        f64,
   pub apm_stereo_guard: bool,
   pub raw_pcm:          bool,
   pub verbose_stats:    bool,
   pub ui_enabled:       bool,
}

/// PhoenixStereo's gain range, in decibels.
pub const MIN_GAIN_DB: f64 = -12.0;
pub const MAX_GAIN_DB: f64 = 30.0;

/// `value` clamped to PhoenixStereo's gain range and rounded to whole decibels.
#[must_use]
pub fn gain_db(value: f64) -> i16 {
   #[expect(clippy::cast_possible_truncation, reason = "clamped to -12..=30 first")]
   let whole = value.clamp(MIN_GAIN_DB, MAX_GAIN_DB).round() as i16;
   whole
}

/// `value` clamped to Opus's 0 to 10 effort and rounded.
#[must_use]
pub fn complexity(value: f64) -> u8 {
   #[expect(clippy::cast_possible_truncation, reason = "clamped to 0..=10 first")]
   let whole = value.clamp(0.0, 10.0).round() as u8;
   whole
}

/// `value` clamped to Opus's 8 to 24 bit sample depth and rounded.
#[must_use]
pub fn lsb_depth(value: f64) -> u8 {
   #[expect(clippy::cast_possible_truncation, reason = "clamped to 8..=24 first")]
   let whole = value.clamp(8.0, 24.0).round() as u8;
   whole
}

/// A yes or no as the INI writes it.
fn flag(value: bool) -> &'static str {
   if value { "true" } else { "false" }
}

/// The `key=value` lines PhoenixStereo reads from `phoenix_stereo.ini`.
#[must_use]
pub fn lines(wanted: &Wanted) -> String {
   format!(
      "enabled={}\ngain_db={}\ncbr={}\nforce_celt={}\nmusic_signal={}\nfullband={}\n\
       disable_dtx={}\ncomplexity={}\nlsb_depth={}\napm_stereo_guard={}\nraw_pcm={}\n\
       verbose_stats={}\nui_enabled={}\n",
      flag(wanted.enabled),
      gain_db(wanted.gain_db),
      flag(wanted.cbr),
      flag(wanted.force_celt),
      flag(wanted.music_signal),
      flag(wanted.fullband),
      flag(wanted.disable_dtx),
      complexity(wanted.complexity),
      lsb_depth(wanted.lsb_depth),
      flag(wanted.apm_stereo_guard),
      flag(wanted.raw_pcm),
      flag(wanted.verbose_stats),
      flag(wanted.ui_enabled),
   )
}

#[cfg(test)]
mod tests {
   use super::*;

   fn wanted() -> Wanted {
      Wanted {
         enabled:          true,
         gain_db:          6.0,
         cbr:              true,
         force_celt:       true,
         music_signal:     true,
         fullband:         true,
         disable_dtx:      true,
         complexity:       10.0,
         lsb_depth:        24.0,
         apm_stereo_guard: true,
         raw_pcm:          true,
         verbose_stats:    false,
         ui_enabled:       false,
      }
   }

   #[test]
   fn every_key_phoenix_stereo_reads_is_written() {
      let text = lines(&wanted());
      for key in [
         "enabled",
         "gain_db",
         "cbr",
         "force_celt",
         "music_signal",
         "fullband",
         "disable_dtx",
         "complexity",
         "lsb_depth",
         "apm_stereo_guard",
         "raw_pcm",
         "verbose_stats",
         "ui_enabled",
      ] {
         assert!(text.lines().any(|line| line.starts_with(&format!("{key}="))), "{key} missing");
      }
      assert!(text.contains("gain_db=6\n"));
      assert!(text.contains("ui_enabled=false\n"));
   }

   #[test]
   fn plugin_defaults_render_the_hooks_own_defaults() {
      // The cogwheel defaults in lib.rs, off at first: gain flat, every encoder
      // switch on, full effort and depth, and no overlay window.
      let text = lines(&Wanted {
         enabled:          true,
         gain_db:          0.0,
         cbr:              true,
         force_celt:       true,
         music_signal:     true,
         fullband:         true,
         disable_dtx:      true,
         complexity:       10.0,
         lsb_depth:        24.0,
         apm_stereo_guard: true,
         raw_pcm:          true,
         verbose_stats:    false,
         ui_enabled:       false,
      });
      assert!(text.contains("gain_db=0\n"), "{text}");
      assert!(text.contains("complexity=10\n"), "{text}");
      assert!(text.contains("lsb_depth=24\n"), "{text}");
      assert!(text.contains("ui_enabled=false\n"), "{text}");
      assert!(text.contains("raw_pcm=true\n"), "{text}");
      assert!(text.contains("verbose_stats=false\n"), "{text}");
   }

   #[test]
   fn numbers_are_clamped_to_what_opus_takes() {
      assert_eq!(gain_db(99.0), 30);
      assert_eq!(gain_db(-99.0), -12);
      assert_eq!(gain_db(2.4), 2);
      assert_eq!(gain_db(2.6), 3);
      assert_eq!(complexity(99.0), 10);
      assert_eq!(complexity(-1.0), 0);
      assert_eq!(lsb_depth(99.0), 24);
      assert_eq!(lsb_depth(0.0), 8);
   }
}
