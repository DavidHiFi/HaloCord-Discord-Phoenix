//! Rewrites the `d` of a voice state frame (opcode 4) so the switches that are on read true.

/// Which parts of the voice state to show as on, whatever the real state is.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Fake {
   pub mute:      bool,
   pub deaf:      bool,
   pub video:     bool,
   /// Fake deafen also shows you muted, the way a real deafen does.
   pub auto_mute: bool,
}

impl Fake {
   #[must_use]
   pub const fn any(self) -> bool {
      self.mute || self.deaf || self.video
   }
}

/// `fake` with fake deafen switched to `on`. When auto-mute is on, switching fake deafen on also switches fake mute on, the way the old clients did. Switching it off leaves fake mute as it was.
#[must_use]
pub const fn deafen_switched(mut fake: Fake, on: bool) -> Fake {
   fake.deaf = on;
   if on && fake.auto_mute {
      fake.mute = true;
   }
   fake
}

/// `d` with each faked field forced to true, or `None` when nothing needs changing.
#[must_use]
pub fn rewrite(d: &str, fake: Fake) -> Option<String> {
   if !d.trim_start().starts_with('{') {
      return None;
   }
   let mute = fake.mute || (fake.deaf && fake.auto_mute);
   let mut out = d.to_owned();
   let mut changed = false;
   for (key, on) in [("self_mute", mute), ("self_deaf", fake.deaf), ("self_video", fake.video)] {
      if on && let Some(next) = force_true(&out, key) {
         out = next;
         changed = true;
      }
   }
   changed.then_some(out)
}

fn skip_space(text: &str, mut at: usize) -> usize {
   while text[at..].starts_with([' ', '\t', '\n', '\r']) {
      at += 1;
   }
   at
}

/// `d` with `key` set to true, or `None` when it already is.
fn force_true(d: &str, key: &str) -> Option<String> {
   let quoted = format!("\"{key}\"");
   if let Some(found) = d.find(&quoted) {
      let colon = skip_space(d, found + quoted.len());
      if !d[colon..].starts_with(':') {
         return None;
      }
      let value = skip_space(d, colon + 1);
      let rest = &d[value..];
      if rest.starts_with("true") {
         return None;
      }
      let old = ["false", "null"].into_iter().find(|old| rest.starts_with(old))?;
      return Some(format!("{}true{}", &d[..value], &rest[old.len()..]));
   }
   let open = d.find('{')?;
   let inner = d[open + 1..].trim_start();
   let comma = if inner.starts_with('}') { "" } else { "," };
   Some(format!("{}{quoted}:true{comma}{}", &d[..=open], &d[open + 1..]))
}

/// Keys like `ctrl+j`, which need Ctrl or Alt so typing never sets them off.
#[derive(PartialEq, Eq, Debug)]
pub struct Keys {
   pub key:   String,
   pub ctrl:  bool,
   pub shift: bool,
   pub alt:   bool,
}

#[must_use]
pub fn shortcut(text: &str) -> Option<Keys> {
   let mut keys = Keys { key: String::new(), ctrl: false, shift: false, alt: false };
   for part in text.split('+').map(str::trim).filter(|part| !part.is_empty()) {
      match part.to_ascii_lowercase().as_str() {
         "ctrl" | "control" | "cmd" | "command" => keys.ctrl = true,
         "shift" => keys.shift = true,
         "alt" | "option" => keys.alt = true,
         _ if keys.key.is_empty() => keys.key = part.to_ascii_uppercase(),
         _ => return None,
      }
   }
   (!keys.key.is_empty() && (keys.ctrl || keys.alt)).then_some(keys)
}

/// The note shown when a switch flips.
#[must_use]
pub fn note(what: &str, on: bool) -> String {
   if on {
      format!("Fake {what} is on. Others see it from your next voice change: join, mute or deafen once.")
   } else {
      format!("Fake {what} is off. Others see your real state from your next voice change.")
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   const FRAME: &str = r#"{"guild_id":"1","channel_id":"2","self_mute":false,"self_deaf":false,"self_video":false,"flags":2}"#;

   #[test]
   fn nothing_on_keeps_the_frame() {
      assert_eq!(rewrite(FRAME, Fake::default()), None);
      assert!(!Fake::default().any());
   }

   #[test]
   fn fake_deafen_also_mutes_by_default() {
      let fake = Fake { deaf: true, auto_mute: true, ..Fake::default() };
      let out = rewrite(FRAME, fake).unwrap();
      assert!(out.contains(r#""self_mute":true"#));
      assert!(out.contains(r#""self_deaf":true"#));
      assert!(out.contains(r#""self_video":false"#));
   }

   #[test]
   fn fake_deafen_alone_when_auto_mute_is_off() {
      let fake = Fake { deaf: true, ..Fake::default() };
      let out = rewrite(FRAME, fake).unwrap();
      assert!(out.contains(r#""self_mute":false"#));
      assert!(out.contains(r#""self_deaf":true"#));
   }

   #[test]
   fn deafen_switch_also_mutes_when_auto_mute_is_on() {
      let fake = deafen_switched(Fake { auto_mute: true, ..Fake::default() }, true);
      assert!(fake.deaf && fake.mute);
      let fake = deafen_switched(Fake { auto_mute: true, mute: true, ..Fake::default() }, false);
      assert!(!fake.deaf && fake.mute);
      let fake = deafen_switched(Fake::default(), true);
      assert!(fake.deaf && !fake.mute);
   }

   #[test]
   fn camera_and_mute() {
      let fake = Fake { mute: true, video: true, ..Fake::default() };
      assert_eq!(
         rewrite(FRAME, fake).unwrap(),
         r#"{"guild_id":"1","channel_id":"2","self_mute":true,"self_deaf":false,"self_video":true,"flags":2}"#
      );
   }

   #[test]
   fn already_true_is_kept() {
      let frame = r#"{"self_mute":true,"self_deaf":true}"#;
      assert_eq!(rewrite(frame, Fake { mute: true, deaf: true, auto_mute: true, ..Fake::default() }), None);
   }

   #[test]
   fn spaces_and_null() {
      let frame = r#"{ "self_mute" : null , "self_deaf": false }"#;
      assert_eq!(rewrite(frame, Fake { mute: true, ..Fake::default() }).unwrap(), r#"{ "self_mute" : true , "self_deaf": false }"#);
   }

   #[test]
   fn missing_keys_are_added() {
      assert_eq!(rewrite("{}", Fake { video: true, ..Fake::default() }).unwrap(), r#"{"self_video":true}"#);
      assert_eq!(rewrite(r#"{"a":1}"#, Fake { mute: true, ..Fake::default() }).unwrap(), r#"{"self_mute":true,"a":1}"#);
   }

   #[test]
   fn not_an_object() {
      assert_eq!(rewrite("null", Fake { mute: true, ..Fake::default() }), None);
      assert_eq!(rewrite(r#"{"self_mute":5}"#, Fake { mute: true, ..Fake::default() }), None);
   }

   #[test]
   fn shortcuts() {
      assert_eq!(shortcut("ctrl+j"), Some(Keys { key: "J".to_owned(), ctrl: true, shift: false, alt: false }));
      assert_eq!(shortcut("Alt + Shift + L").map(|keys| (keys.alt, keys.shift)), Some((true, true)));
      assert_eq!(shortcut("j"), None);
      assert_eq!(shortcut(""), None);
      assert_eq!(shortcut("ctrl+j+k"), None);
   }

   #[test]
   fn notes() {
      assert!(note("mute", true).contains("on"));
      assert!(note("deafen", false).contains("real state"));
   }
}
