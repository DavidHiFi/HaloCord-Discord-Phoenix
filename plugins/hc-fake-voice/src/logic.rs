//! Rewrites the `d` of a voice state frame (opcode 4) so the switches that are on read true, and so a cut mic reads unmuted.

/// Which parts of the voice state to show as on, whatever the real state is.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Fake {
   pub mute:      bool,
   pub deaf:      bool,
   pub video:     bool,
   /// Show as sharing a screen while nothing is shared.
   pub stream:    bool,
   /// Show as in a Watch Together activity while in none.
   pub game:      bool,
   /// Fake deafen also shows you muted, the way a real deafen does.
   pub auto_mute: bool,
   /// The mic is really muted while others see it unmuted.
   pub cut_mic:   bool,
}

impl Fake {
   #[must_use]
   pub const fn any(self) -> bool {
      self.mute || self.deaf || self.video || self.stream || self.game || self.cut_mic
   }

   /// Whether others are shown muted.
   #[must_use]
   pub const fn shows_mute(self) -> bool {
      self.mute || (self.deaf && self.auto_mute)
   }
}

/// `fake` with fake deafen switched to `on`. When auto-mute is on, fake mute follows it both ways, as FakeMuteDeafen did.
#[must_use]
pub const fn deafen_switched(mut fake: Fake, on: bool) -> Fake {
   fake.deaf = on;
   if fake.auto_mute {
      fake.mute = on;
   }
   fake
}

/// Which real switch to flip and put back so the client sends its voice state again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nudge {
   Mute,
   Deafen,
}

/// The switch that never opens a closed mic or ends a real deafen while it is flipped.
#[must_use]
pub const fn nudge(self_mute: bool, self_deaf: bool) -> Nudge {
   if self_mute && !self_deaf { Nudge::Deafen } else { Nudge::Mute }
}

/// The voice state a frame carries, for the log.
#[must_use]
pub fn sent(d: &str) -> String {
   let word = |key| match read(d, key) {
      Some(true) => "on",
      Some(false) => "off",
      None => "not sent",
   };
   format!("mute {}, deafen {}", word("self_mute"), word("self_deaf"))
}

/// `d` with each faked field forced to true, or `None` when nothing needs changing. A cut mic forces `self_mute` to false unless the frame is deafened or fake mute shows it muted.
#[must_use]
pub fn rewrite(d: &str, fake: Fake) -> Option<String> {
   if !d.trim_start().starts_with('{') {
      return None;
   }
   let mut out = d.to_owned();
   let mut changed = false;
   for (key, on) in [
      ("self_mute", fake.shows_mute()),
      ("self_deaf", fake.deaf),
      ("self_video", fake.video),
      ("self_stream", fake.stream),
   ] {
      if on && let Some(next) = force(&out, key, true) {
         out = next;
         changed = true;
      }
   }
   if fake.cut_mic && !fake.shows_mute() && !fake.deaf && read(&out, "self_deaf") != Some(true) && let Some(next) = force(&out, "self_mute", false) {
      out = next;
      changed = true;
   }
   changed.then_some(out)
}

/// The activity a fake game shows: Watch Together, as the old clients launched it.
pub const FAKE_ACTIVITY: &str = r#"{"name":"Watch Together","type":0,"application_id":"880218394199220334"}"#;

/// The `d` of a presence frame (opcode 3) with the fake activity first in `activities`, or `None` when fake game is off or it is already there.
#[must_use]
pub fn presence_rewrite(d: &str, fake: Fake) -> Option<String> {
   if !fake.game || !d.trim_start().starts_with('{') || d.contains(FAKE_ACTIVITY) {
      return None;
   }
   if d.contains("\"activities\"") {
      let rest = value_at(d, "activities")?;
      if let Some(after) = rest.strip_prefix('[') {
         let open = d.len() - rest.len();
         let comma = if after.trim_start().starts_with(']') { "" } else { "," };
         return Some(format!("{}[{FAKE_ACTIVITY}{comma}{after}", &d[..open]));
      }
      if let Some(after) = rest.strip_prefix("null") {
         let at = d.len() - rest.len();
         return Some(format!("{}[{FAKE_ACTIVITY}]{after}", &d[..at]));
      }
      return None;
   }
   let open = d.find('{')?;
   let inner = d[open + 1..].trim_start();
   let comma = if inner.starts_with('}') { "" } else { "," };
   Some(format!("{}\"activities\":[{FAKE_ACTIVITY}]{comma}{}", &d[..=open], &d[open + 1..]))
}

/// `activities` as JSON text with the fake activity first.
#[must_use]
pub fn prepend_activity(activities: &str) -> String {
   let text = activities.trim();
   if text == "null" || text.is_empty() {
      return format!("[{FAKE_ACTIVITY}]");
   }
   if let Some(inner) = text.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
      if inner.trim().is_empty() {
         return format!("[{FAKE_ACTIVITY}]");
      }
      return format!("[{FAKE_ACTIVITY},{inner}]");
   }
   format!("[{FAKE_ACTIVITY}]")
}

/// The note shown when fake activity flips. Unlike the voice switches it cannot be resent at once, since no presence frame is sent for it.
#[must_use]
pub fn game_note(on: bool) -> String {
   if on {
      String::from("Fake activity is on. You see it over your name now; others see it when your status next changes.")
   } else {
      String::from("Fake activity is off. Others see your real activity when your status next changes.")
   }
}

/// Whether a voice state frame joins or stays in a channel with the real mic open, the moment a cut mic has to mute it.
#[must_use]
pub fn joins_unmuted(d: &str) -> bool {
   read(d, "self_mute") == Some(false) && value_at(d, "channel_id").is_some_and(|rest| rest.starts_with('"'))
}

fn skip_space(text: &str, mut at: usize) -> usize {
   while text[at..].starts_with([' ', '\t', '\n', '\r']) {
      at += 1;
   }
   at
}

/// Where the value of `key` starts in `d`.
fn value_at<'a>(d: &'a str, key: &str) -> Option<&'a str> {
   let quoted = format!("\"{key}\"");
   let found = d.find(&quoted)?;
   let colon = skip_space(d, found + quoted.len());
   d[colon..].starts_with(':').then(|| &d[skip_space(d, colon + 1)..])
}

/// `key` as a bool, or `None` when it is missing or not a bool.
fn read(d: &str, key: &str) -> Option<bool> {
   let rest = value_at(d, key)?;
   if rest.starts_with("true") {
      Some(true)
   } else if rest.starts_with("false") {
      Some(false)
   } else {
      None
   }
}

/// `d` with `key` set to `to`, or `None` when it already is.
fn force(d: &str, key: &str, to: bool) -> Option<String> {
   let quoted = format!("\"{key}\"");
   let want = if to { "true" } else { "false" };
   if d.contains(&quoted) {
      let rest = value_at(d, key)?;
      let value = d.len() - rest.len();
      if rest.starts_with(want) {
         return None;
      }
      let old = ["true", "false", "null"].into_iter().find(|old| rest.starts_with(old))?;
      return Some(format!("{}{want}{}", &d[..value], &rest[old.len()..]));
   }
   let open = d.find('{')?;
   let inner = d[open + 1..].trim_start();
   let comma = if inner.starts_with('}') { "" } else { "," };
   Some(format!("{}{quoted}:{want}{comma}{}", &d[..=open], &d[open + 1..]))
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

/// The note shown when a switch flips. `live` says the change already reached others in the call.
#[must_use]
pub fn note(what: &str, on: bool, live: bool) -> String {
   let state = if on { "on" } else { "off" };
   if live {
      format!("Fake {what} is {state}. Others in your call see it now.")
   } else {
      format!("Fake {what} is {state}. Others see it when you next join a call.")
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
      assert!(!fake.deaf && !fake.mute);
      let fake = deafen_switched(Fake { mute: true, deaf: true, ..Fake::default() }, false);
      assert!(!fake.deaf && fake.mute);
      let fake = deafen_switched(Fake::default(), true);
      assert!(fake.deaf && !fake.mute);
   }

   #[test]
   fn deafen_on_then_off_leaves_the_frame_alone() {
      let off = Fake { auto_mute: true, ..Fake::default() };
      let back = deafen_switched(deafen_switched(off, true), false);
      assert_eq!(back, off);
      assert_eq!(rewrite(FRAME, back), None);
   }

   #[test]
   fn a_nudge_keeps_a_closed_mic_closed() {
      assert_eq!(nudge(true, false), Nudge::Deafen);
      assert_eq!(nudge(false, false), Nudge::Mute);
      assert_eq!(nudge(true, true), Nudge::Mute);
      assert_eq!(nudge(false, true), Nudge::Mute);
   }

   #[test]
   fn the_log_names_what_was_sent() {
      let fake = Fake { deaf: true, auto_mute: true, ..Fake::default() };
      assert_eq!(sent(FRAME), "mute off, deafen off");
      assert_eq!(sent(&rewrite(FRAME, fake).unwrap()), "mute on, deafen on");
      assert_eq!(sent("{}"), "mute not sent, deafen not sent");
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
      assert!(note("mute", true, true).contains("see it now"));
      assert!(note("deafen", false, false).contains("next join"));
   }

   #[test]
   fn cut_mic_shows_unmuted() {
      let frame = r#"{"channel_id":"2","self_mute":true,"self_deaf":false}"#;
      let cut = Fake { cut_mic: true, ..Fake::default() };
      assert_eq!(rewrite(frame, cut).unwrap(), r#"{"channel_id":"2","self_mute":false,"self_deaf":false}"#);
      assert_eq!(rewrite(FRAME, cut), None);
   }

   #[test]
   fn cut_mic_gives_way_to_deafen_and_fake_mute() {
      let deafened = r#"{"self_mute":true,"self_deaf":true}"#;
      assert_eq!(rewrite(deafened, Fake { cut_mic: true, ..Fake::default() }), None);
      let muted = r#"{"self_mute":true,"self_deaf":false}"#;
      assert_eq!(rewrite(muted, Fake { cut_mic: true, mute: true, ..Fake::default() }), None);
      assert!(Fake { cut_mic: true, ..Fake::default() }.any());
   }

   #[test]
   fn join_with_open_mic() {
      assert!(joins_unmuted(FRAME));
      assert!(!joins_unmuted(r#"{"channel_id":null,"self_mute":false}"#));
      assert!(!joins_unmuted(r#"{"channel_id":"2","self_mute":true}"#));
   }

   #[test]
   fn fake_stream_forces_self_stream() {
      let fake = Fake { stream: true, ..Fake::default() };
      assert!(fake.any());
      assert_eq!(
         rewrite(FRAME, fake).unwrap(),
         r#"{"self_stream":true,"guild_id":"1","channel_id":"2","self_mute":false,"self_deaf":false,"self_video":false,"flags":2}"#
      );
      let on = r#"{"self_stream":true}"#;
      assert_eq!(rewrite(on, fake), None);
   }

   #[test]
   fn presence_rewrite_puts_the_fake_activity_first() {
      let fake = Fake { game: true, ..Fake::default() };
      assert!(fake.any());
      let frame = r#"{"status":"online","activities":[{"name":"Game","type":0}]}"#;
      assert_eq!(
         presence_rewrite(frame, fake).unwrap(),
         format!(r#"{{"status":"online","activities":[{FAKE_ACTIVITY},{{"name":"Game","type":0}}]}}"#)
      );
      assert_eq!(presence_rewrite(r#"{"activities":[]}"#, fake).unwrap(), format!(r#"{{"activities":[{FAKE_ACTIVITY}]}}"#));
      assert_eq!(presence_rewrite(r#"{"activities":null}"#, fake).unwrap(), format!(r#"{{"activities":[{FAKE_ACTIVITY}]}}"#));
      assert_eq!(presence_rewrite(r#"{"status":"online"}"#, fake).unwrap(), format!(r#"{{"activities":[{FAKE_ACTIVITY}],"status":"online"}}"#));
      assert_eq!(presence_rewrite(frame, Fake::default()), None);
      let already = format!(r#"{{"activities":[{FAKE_ACTIVITY}]}}"#);
      assert_eq!(presence_rewrite(&already, fake), None);
   }

   #[test]
   fn prepend_activity_cases() {
      assert_eq!(prepend_activity("null"), format!("[{FAKE_ACTIVITY}]"));
      assert_eq!(prepend_activity("[]"), format!("[{FAKE_ACTIVITY}]"));
      assert_eq!(prepend_activity(r#"[{"name":"Game"}]"#), format!(r#"[{FAKE_ACTIVITY},{{"name":"Game"}}]"#));
   }

   #[test]
   fn game_notes() {
      assert!(game_note(true).contains("You see it"));
      assert!(game_note(false).contains("real activity"));
   }
}
