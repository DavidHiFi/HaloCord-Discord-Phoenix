//! What Fake Voice sends, asks for and draws: the voice state frame (opcode 4) with the switches that are on, the fake stream and activity of the call you are in, and the signs on your own row.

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

   /// The switches a voice state frame carries. A stream and an activity are asked for on their own.
   #[must_use]
   pub const fn in_frame(self) -> Self {
      Self { stream: false, game: false, ..self }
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

/// The voice channel you are in. No server means a call in a DM or group.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Call {
   pub guild:   Option<u64>,
   pub channel: u64,
}

impl Call {
   fn guild_field(self) -> String {
      self.guild.map_or_else(String::new, |guild| format!(r#""guild_id":"{guild}","#))
   }

   /// What `announce_stream` takes.
   #[must_use]
   pub fn stream_args(self) -> String {
      format!(r#"{{{}"channel_id":"{}"}}"#, self.guild_field(), self.channel)
   }

   /// What `end_announced_stream` takes.
   #[must_use]
   pub fn end_stream_args(self, me: u64) -> String {
      format!(r#"{{{}"channel_id":"{}","user_id":"{me}"}}"#, self.guild_field(), self.channel)
   }

   /// What `launch_activity` and `leave_activity` take, for Watch Together.
   #[must_use]
   pub fn activity_args(self) -> String {
      format!(r#"{{"channel_id":"{}","application_id":"{WATCH_TOGETHER}"}}"#, self.channel)
   }
}

/// A fake stream or activity asked for in `call`. `live` is false when it was refused, or when a real one took its place; either way it is not asked for again in that call until it is switched off.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Asked {
   pub call: Call,
   pub live: bool,
}

/// What has to happen for a fake stream or activity to match its switch.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
   Nothing,
   /// The call it was in is over, and it went with it.
   Forget,
   End(Call),
   Start(Call),
}

/// The next step for a switch that is `on`, in `call`, with `asked` outstanding. `real` is a real stream of yours, which is never replaced or ended.
#[must_use]
pub fn step(on: bool, call: Option<Call>, asked: Option<Asked>, real: bool) -> Step {
   match (asked, call) {
      (Some(asked), Some(call)) if asked.call == call => match (on, asked.live) {
         (true, _) => Step::Nothing,
         (false, true) => Step::End(call),
         (false, false) => Step::Forget,
      },
      (Some(_), _) => Step::Forget,
      (None, Some(call)) if on && !real => Step::Start(call),
      (None, _) => Step::Nothing,
   }
}

/// Your real voice state.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Real {
   pub mute:  bool,
   pub deaf:  bool,
   pub video: bool,
}

/// The signs drawn on your own row and tile.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Signs {
   pub mute:   bool,
   pub deaf:   bool,
   pub video:  bool,
   pub stream: bool,
}

/// The signs others see and Discord does not draw for you, since it draws your real state. Nothing is drawn twice.
#[must_use]
pub const fn signs(fake: Fake, real: Real, stream_live: bool) -> Signs {
   Signs {
      mute:   fake.shows_mute() && !real.mute && !real.deaf,
      deaf:   fake.deaf && !real.deaf,
      video:  fake.video && !real.video,
      stream: stream_live,
   }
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

/// The key Fake Voice adds to your own incoming voice state, so the Stream Deck plugin shows the same switches. Only this client sees it.
pub const STAMP_KEY: &str = "hc_fake_voice";
/// Keys the Stream Deck plugin adds to an outgoing voice state to switch fake mute or deafen here. They are taken off before Discord sees the frame.
pub const DECK_MUTE: &str = "hc_deck_fake_mute";
pub const DECK_DEAFEN: &str = "hc_deck_fake_deafen";

/// What a Stream Deck key asked for: each switch set to on or off, or left alone.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct DeckAsk {
   pub mute:   Option<bool>,
   pub deafen: Option<bool>,
}

impl DeckAsk {
   #[must_use]
   pub const fn any(self) -> bool {
      self.mute.is_some() || self.deafen.is_some()
   }
}

/// `d` without the Stream Deck's keys, and what they asked for.
#[must_use]
pub fn take_deck(d: &str) -> (String, DeckAsk) {
   let mut out = d.to_owned();
   let mut ask = DeckAsk::default();
   for key in [DECK_MUTE, DECK_DEAFEN] {
      let Some(on) = read(&out, key) else {
         continue;
      };
      let Some(next) = remove(&out, key) else {
         continue;
      };
      out = next;
      if key == DECK_MUTE {
         ask.mute = Some(on);
      } else {
         ask.deafen = Some(on);
      }
   }
   (out, ask)
}

/// `fake` with a Stream Deck key's switches applied. Fake deafen follows auto-mute as the panel button does; a mute asked for in the same frame wins.
#[must_use]
pub const fn apply_deck(mut fake: Fake, ask: DeckAsk) -> Fake {
   if let Some(on) = ask.deafen {
      fake = deafen_switched(fake, on);
   }
   if let Some(on) = ask.mute {
      fake.mute = on;
   }
   fake
}

/// The stamp's value: the fake mute and deafen switches as the panel shows them.
#[must_use]
pub fn stamp(fake: Fake) -> String {
   format!(r#"{{"mute":{},"deafen":{}}}"#, fake.mute, fake.deaf)
}

/// `d` without `key` and its true, false or null value, or `None` when it is not there.
fn remove(d: &str, key: &str) -> Option<String> {
   let quoted = format!("\"{key}\"");
   let start = d.find(&quoted)?;
   let rest = value_at(d, key)?;
   let old = ["true", "false", "null"].into_iter().find(|old| rest.starts_with(old))?;
   let end = d.len() - rest.len() + old.len();
   let after = skip_space(d, end);
   if d[after..].starts_with(',') {
      return Some(format!("{}{}", &d[..start], &d[skip_space(d, after + 1)..]));
   }
   let before = d[..start].trim_end();
   if let Some(comma) = before.strip_suffix(',') {
      return Some(format!("{comma}{}", &d[end..]));
   }
   // The only member: `{"key":true}` becomes `{}`.
   before.ends_with('{').then(|| format!("{before}{}", &d[after..]))
}

/// Watch Together's application.
const WATCH_TOGETHER: &str = "880218394199220334";

/// The activity a fake game shows outside a call: Watch Together, which is launched for real in one.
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

/// The note shown when fake activity or fake screen sharing flips. `asked` is how it went in the call you are in, or `None` outside one.
#[must_use]
pub fn asked_note(what: &str, on: bool, asked: Option<bool>) -> String {
   match (on, asked) {
      (true, Some(false)) => format!("Fake {what} is on, but Discord did not take it in this call."),
      (_, asked) => note(what, on, asked.is_some()),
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
   fn fake_mute_shows_muted_while_the_mic_stays_open() {
      // The client sends its real state, mic open; the call is told muted, and nothing else changes.
      let out = rewrite(FRAME, Fake { mute: true, ..Fake::default() }).unwrap();
      assert_eq!(out, FRAME.replace(r#""self_mute":false"#, r#""self_mute":true"#));
      // The resend flips the real mic shut for a moment and back, so it ends open.
      assert_eq!(nudge(false, false), Nudge::Mute);
   }

   const ALL: Fake = Fake { mute: true, deaf: true, video: false, stream: false, game: false, auto_mute: true, cut_mic: false };

   #[test]
   fn a_deck_key_is_taken_off_wherever_it_sits() {
      let end = FRAME.replace('}', r#","hc_deck_fake_mute":true}"#);
      assert_eq!(take_deck(&end), (FRAME.to_owned(), DeckAsk { mute: Some(true), deafen: None }));
      let start = FRAME.replace('{', r#"{"hc_deck_fake_deafen":false,"#);
      assert_eq!(take_deck(&start), (FRAME.to_owned(), DeckAsk { mute: None, deafen: Some(false) }));
      let middle = FRAME.replace(r#""self_mute""#, r#""hc_deck_fake_mute" : false , "hc_deck_fake_deafen":true,"self_mute""#);
      assert_eq!(take_deck(&middle), (FRAME.to_owned(), DeckAsk { mute: Some(false), deafen: Some(true) }));
      let alone = r#"{"hc_deck_fake_mute":true}"#;
      assert_eq!(take_deck(alone).0, "{}");
   }

   #[test]
   fn a_frame_without_deck_keys_passes_as_it_is() {
      let (out, ask) = take_deck(FRAME);
      assert_eq!(out, FRAME);
      assert!(!ask.any());
   }

   #[test]
   fn deck_deafen_moves_mute_with_it_like_the_panel() {
      let on = apply_deck(Fake { auto_mute: true, ..Fake::default() }, DeckAsk { mute: None, deafen: Some(true) });
      assert_eq!(on, deafen_switched(Fake { auto_mute: true, ..Fake::default() }, true));
      assert!(on.mute && on.deaf);
      let off = apply_deck(on, DeckAsk { mute: None, deafen: Some(false) });
      assert!(!off.mute && !off.deaf);
      // Without auto-mute, deafen leaves fake mute where it was.
      let alone = apply_deck(Fake::default(), DeckAsk { mute: None, deafen: Some(true) });
      assert!(alone.deaf && !alone.mute);
      // A mute asked for in the same frame wins over the one deafen carried.
      let both = apply_deck(Fake { auto_mute: true, ..Fake::default() }, DeckAsk { mute: Some(false), deafen: Some(true) });
      assert!(both.deaf && !both.mute);
   }

   #[test]
   fn a_deck_press_reaches_the_call_without_its_key() {
      let pressed = FRAME.replace('}', r#","hc_deck_fake_mute":true}"#);
      let (frame, ask) = take_deck(&pressed);
      let fake = apply_deck(Fake::default(), ask);
      let out = rewrite(&frame, fake).unwrap();
      assert!(!out.contains("hc_deck"));
      assert_eq!(read(&out, "self_mute"), Some(true));
      assert_eq!(read(&out, "self_deaf"), Some(false));
   }

   #[test]
   fn a_deck_press_that_changes_nothing_still_loses_its_key() {
      let pressed = FRAME.replace('}', r#","hc_deck_fake_mute":false}"#);
      let (frame, ask) = take_deck(&pressed);
      assert_eq!(rewrite(&frame, apply_deck(Fake::default(), ask)), None);
      assert_eq!(frame, FRAME);
   }

   #[test]
   fn the_stamp_shows_the_panel_switches() {
      assert_eq!(stamp(ALL), r#"{"mute":true,"deafen":true}"#);
      assert_eq!(stamp(Fake { deaf: true, ..Fake::default() }), r#"{"mute":false,"deafen":true}"#);
      assert_eq!(stamp(Fake::default()), r#"{"mute":false,"deafen":false}"#);
   }

   #[test]
   fn the_switch_over_keeps_others_seeing_muted_and_deafened() {
      // The deck had fake mute and deafen on; the same two switches set here show the call the same frame.
      let out = rewrite(FRAME, ALL).unwrap();
      assert_eq!(read(&out, "self_mute"), Some(true));
      assert_eq!(read(&out, "self_deaf"), Some(true));
      // A deck key that repeats what is already on changes nothing.
      assert_eq!(apply_deck(ALL, DeckAsk { mute: Some(true), deafen: Some(true) }), ALL);
   }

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

   const CALL: Call = Call { guild: Some(1), channel: 2 };

   #[test]
   fn a_fake_stream_leaves_the_frame_alone() {
      let fake = Fake { stream: true, game: true, ..Fake::default() };
      assert!(fake.any());
      assert!(!fake.in_frame().any());
      assert_eq!(rewrite(FRAME, fake), None);
   }

   #[test]
   fn what_the_commands_take() {
      let dm = Call { guild: None, channel: 2 };
      assert_eq!(CALL.stream_args(), r#"{"guild_id":"1","channel_id":"2"}"#);
      assert_eq!(dm.stream_args(), r#"{"channel_id":"2"}"#);
      assert_eq!(CALL.end_stream_args(3), r#"{"guild_id":"1","channel_id":"2","user_id":"3"}"#);
      assert_eq!(dm.activity_args(), r#"{"channel_id":"2","application_id":"880218394199220334"}"#);
   }

   #[test]
   fn a_switch_starts_once_and_ends_its_own() {
      let live = Some(Asked { call: CALL, live: true });
      let refused = Some(Asked { call: CALL, live: false });
      assert_eq!(step(true, Some(CALL), None, false), Step::Start(CALL));
      assert_eq!(step(true, Some(CALL), live, false), Step::Nothing);
      assert_eq!(step(true, Some(CALL), refused, false), Step::Nothing);
      assert_eq!(step(false, Some(CALL), live, false), Step::End(CALL));
      assert_eq!(step(false, Some(CALL), refused, false), Step::Forget);
      assert_eq!(step(true, None, None, false), Step::Nothing);
   }

   #[test]
   fn a_real_stream_is_left_alone() {
      assert_eq!(step(true, Some(CALL), None, true), Step::Nothing);
      assert_eq!(step(false, Some(CALL), None, true), Step::Nothing);
   }

   #[test]
   fn another_call_starts_over() {
      let live = Some(Asked { call: CALL, live: true });
      let other = Call { guild: Some(1), channel: 9 };
      assert_eq!(step(true, Some(other), live, false), Step::Forget);
      assert_eq!(step(true, None, live, false), Step::Forget);
   }

   #[test]
   fn signs_show_only_what_is_faked() {
      let deaf = Fake { deaf: true, auto_mute: true, ..Fake::default() };
      let open = Real::default();
      assert_eq!(signs(deaf, open, false), Signs { mute: true, deaf: true, ..Signs::default() });
      let muted = Real { mute: true, ..open };
      assert_eq!(signs(deaf, muted, false), Signs { deaf: true, ..Signs::default() });
      let deafened = Real { mute: true, deaf: true, ..open };
      assert_eq!(signs(deaf, deafened, false), Signs::default());
      let all = Fake { mute: true, video: true, ..Fake::default() };
      assert_eq!(signs(all, open, true), Signs { mute: true, video: true, stream: true, ..Signs::default() });
      assert_eq!(signs(Fake::default(), open, false), Signs::default());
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
   fn asked_notes() {
      assert!(asked_note("activity", true, Some(true)).contains("see it now"));
      assert!(asked_note("activity", true, Some(false)).contains("did not take it"));
      assert!(asked_note("activity", true, None).contains("next join"));
      assert!(asked_note("activity", false, Some(false)).contains("is off"));
   }
}
