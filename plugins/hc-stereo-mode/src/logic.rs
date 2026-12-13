//! Decides what the Stereo Mode button does from Phoenix's input profile and the saved one.

/// Phoenix's input profile with no echo cancelling, noise suppression or auto gain.
pub const STUDIO: &str = "studio";

/// What Phoenix's `voice_input_profile` command reports, from its JSON
/// (`{"available":[...],"profile":"custom"}`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Profiles {
   pub current:   String,
   pub available: Vec<String>,
}

/// One step for the plugin to take.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Step {
   /// Save `save`, then switch Phoenix to [`STUDIO`].
   Studio { save: String },
   /// Switch Phoenix back to `profile`, then forget it.
   Restore { profile: String },
   /// Already on studio: only mark stereo mode on, keeping what is saved.
   MarkOn,
   /// Phoenix already left studio some other way: mark stereo mode off and forget the saved one.
   MarkOff,
   /// On studio with nothing usable saved: mark off and tell the user to pick a profile.
   NothingSaved,
}

/// Whether `name` is a plain profile name, safe to put in a command's JSON.
#[must_use]
pub fn is_name(name: &str) -> bool {
   !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The step that takes stereo mode to `want_on`, from the current profiles and the saved one.
#[must_use]
pub fn plan(want_on: bool, profiles: &Profiles, saved: &str) -> Step {
   let on_studio = profiles.current == STUDIO;
   if want_on {
      return if on_studio { Step::MarkOn } else { Step::Studio { save: profiles.current.clone() } };
   }
   if !on_studio {
      return Step::MarkOff;
   }
   let saved = saved.trim();
   let known = profiles.available.is_empty() || profiles.available.iter().any(|name| name == saved);
   if is_name(saved) && saved != STUDIO && known {
      Step::Restore { profile: saved.to_owned() }
   } else {
      Step::NothingSaved
   }
}

/// The profiles in `json`, or `None` when it has no usable `profile`.
#[must_use]
pub fn profiles_of(json: &str) -> Option<Profiles> {
   let current = string_after(json, "\"profile\"")?;
   if !is_name(&current) {
      return None;
   }
   let available = list_after(json, "\"available\"").unwrap_or_default().into_iter().filter(|name| is_name(name)).collect();
   Some(Profiles { current, available })
}

/// The JSON arguments for `set_voice_input_profile`, or `None` for a name that is not plain.
#[must_use]
pub fn set_args(profile: &str) -> Option<String> {
   is_name(profile).then(|| format!("{{\"profile\":\"{profile}\"}}"))
}

/// The button's label for each state.
#[must_use]
pub const fn label(on: bool) -> &'static str {
   if on { "Stereo mode: on (no voice processing)" } else { "Stereo mode: off (your normal voice settings)" }
}

/// Text after `"key":`, skipping spaces, or `None` when the key is missing.
fn value_after<'a>(json: &'a str, key: &str) -> Option<&'a str> {
   let after = json.split(key).nth(1)?;
   Some(after.trim_start().strip_prefix(':')?.trim_start())
}

fn string_after(json: &str, key: &str) -> Option<String> {
   let rest = value_after(json, key)?.strip_prefix('"')?;
   Some(rest.get(..rest.find('"')?)?.to_owned())
}

fn list_after(json: &str, key: &str) -> Option<Vec<String>> {
   let rest = value_after(json, key)?.strip_prefix('[')?;
   let inside = rest.get(..rest.find(']')?)?;
   Some(inside.split(',').map(|item| item.trim().trim_matches('"').to_owned()).filter(|item| !item.is_empty()).collect())
}

#[cfg(test)]
mod tests {
   use super::*;

   fn on(current: &str) -> Profiles {
      Profiles { current: current.to_owned(), available: vec!["voice_isolation".into(), "studio".into(), "custom".into()] }
   }

   #[test]
   fn reads_the_profiles() {
      let read = profiles_of(r#"{"available":["voice_isolation","studio","custom"],"profile":"custom"}"#).unwrap();
      assert_eq!(read, on("custom"));
      let spaced = profiles_of(r#"{"profile": "studio", "available": [ "studio" ]}"#).unwrap();
      assert_eq!(spaced.current, "studio");
      assert_eq!(spaced.available, vec!["studio".to_owned()]);
      assert_eq!(profiles_of(r#"{"profile":"custom"}"#).unwrap().available, Vec::<String>::new());
   }

   #[test]
   fn rejects_bad_answers() {
      assert_eq!(profiles_of("null"), None);
      assert_eq!(profiles_of(""), None);
      assert_eq!(profiles_of(r#"{"profile":""}"#), None);
      assert_eq!(profiles_of(r#"{"profile":"a\"b"}"#), None);
      assert_eq!(profiles_of(r#"{"profile":"a b"}"#), None);
   }

   #[test]
   fn turning_on_saves_the_current_profile() {
      assert_eq!(plan(true, &on("custom"), ""), Step::Studio { save: "custom".into() });
      assert_eq!(plan(true, &on("voice_isolation"), "custom"), Step::Studio { save: "voice_isolation".into() });
   }

   #[test]
   fn turning_on_while_on_studio_only_marks_it() {
      assert_eq!(plan(true, &on("studio"), "custom"), Step::MarkOn);
   }

   #[test]
   fn turning_off_restores_the_saved_profile() {
      assert_eq!(plan(false, &on("studio"), "custom"), Step::Restore { profile: "custom".into() });
      assert_eq!(plan(false, &on("studio"), "  voice_isolation "), Step::Restore { profile: "voice_isolation".into() });
   }

   #[test]
   fn turning_off_after_leaving_studio_elsewhere_only_marks_it() {
      assert_eq!(plan(false, &on("custom"), "voice_isolation"), Step::MarkOff);
   }

   #[test]
   fn turning_off_without_a_usable_saved_profile_says_so() {
      assert_eq!(plan(false, &on("studio"), ""), Step::NothingSaved);
      assert_eq!(plan(false, &on("studio"), "studio"), Step::NothingSaved);
      assert_eq!(plan(false, &on("studio"), "x\",\"y"), Step::NothingSaved);
      assert_eq!(plan(false, &on("studio"), "gone_profile"), Step::NothingSaved);
   }

   #[test]
   fn an_unknown_list_trusts_the_saved_name() {
      let bare = Profiles { current: STUDIO.into(), available: Vec::new() };
      assert_eq!(plan(false, &bare, "custom"), Step::Restore { profile: "custom".into() });
   }

   #[test]
   fn builds_safe_arguments() {
      assert_eq!(set_args("studio").as_deref(), Some(r#"{"profile":"studio"}"#));
      assert_eq!(set_args("a\"b"), None);
      assert_eq!(set_args(""), None);
   }

   #[test]
   fn labels_say_the_state() {
      assert!(label(true).contains("on"));
      assert!(label(false).contains("off"));
   }
}
