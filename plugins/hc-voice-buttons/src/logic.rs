//! Voice Buttons' logic: the people list, the words on it, and which button a press was.

/// The most people the box lists.
pub const MOST_SHOWN: usize = 50;

/// First tag of the DM buttons, one per row.
pub const DM_BASE: u32 = 1000;
/// First tag of the mute buttons, one per row.
pub const MUTE_BASE: u32 = 2000;
/// First tag of the name texts, one per row.
pub const NAME_BASE: u32 = 3000;

/// First tag of the server buttons, one per row.
pub const SERVER_BASE: u32 = 4000;

/// First tag of the deafen buttons, one per row.
pub const DEAFEN_BASE: u32 = 5000;

/// Someone in the call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
   pub user:      u64,
   pub name:      String,
   pub speaking:  bool,
   pub muted:     bool,
   pub deafened:  bool,
   pub video:     bool,
   pub streaming: bool,
}

/// What a press on a row's button asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
   Dm(usize),
   Mute(usize),
   Server(usize),
   Deafen(usize),
}

/// Which row button `tag` is, if it is one.
#[must_use]
pub fn press(tag: u32) -> Option<Press> {
   let row = |base: u32| usize::try_from(tag - base).ok().filter(|row| *row < MOST_SHOWN);
   if (DM_BASE..MUTE_BASE).contains(&tag) {
      row(DM_BASE).map(Press::Dm)
   } else if (MUTE_BASE..NAME_BASE).contains(&tag) {
      row(MUTE_BASE).map(Press::Mute)
   } else if (SERVER_BASE..DEAFEN_BASE).contains(&tag) {
      row(SERVER_BASE).map(Press::Server)
   } else if tag >= DEAFEN_BASE {
      row(DEAFEN_BASE).map(Press::Deafen)
   } else {
      None
   }
}

/// The name shown while the real one is still being looked up.
#[must_use]
pub fn placeholder(user: u64) -> String {
   format!("User {user}")
}

/// Everyone in the call, by name, at most [`MOST_SHOWN`], and how many more there were.
/// `me` is left out unless `include_self`: the original's own-row setting chooses that.
#[must_use]
pub fn rows(mut people: Vec<Person>, me: Option<u64>, include_self: bool) -> (Vec<Person>, usize) {
   if !include_self {
      people.retain(|person| Some(person.user) != me);
   }
   people.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.user.cmp(&b.user)));
   people.dedup_by_key(|person| person.user);
   let hidden = people.len().saturating_sub(MOST_SHOWN);
   people.truncate(MOST_SHOWN);
   (people, hidden)
}

/// What the voice engine says about someone, in a few words.
#[must_use]
pub fn status(person: &Person) -> String {
   let mut parts = Vec::new();
   if person.speaking {
      parts.push("speaking");
   }
   if person.deafened {
      parts.push("deafened");
   } else if person.muted {
      parts.push("muted");
   }
   if person.streaming {
      parts.push("streaming");
   } else if person.video {
      parts.push("camera on");
   }
   parts.join(", ")
}

/// The row's text: the name, then the status in brackets when there is one.
#[must_use]
pub fn line(person: &Person) -> String {
   match status(person).as_str() {
      "" => person.name.clone(),
      status => format!("{} ({status})", person.name),
   }
}

/// The label of a mute button, from whether they are muted for you now.
#[must_use]
pub const fn mute_label(muted_for_me: bool) -> &'static str {
   if muted_for_me { "Unmute for me" } else { "Mute for me" }
}

/// Whether someone counts as deafened for you: muted by you, and their camera hidden by you
/// when the deafen button hides cameras.
#[must_use]
pub const fn deafened_for_me(muted_for_me: bool, video_off_for_me: bool, disable_video: bool) -> bool {
   muted_for_me && (!disable_video || video_off_for_me)
}

/// What a button on someone's row does, in the original's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
   Chat,
   Mute,
   Deafen,
}

/// The buttons that are switched on.
#[must_use]
pub fn shown(chat: bool, mute: bool, deafen: bool) -> Vec<Kind> {
   [(Kind::Chat, chat), (Kind::Mute, mute), (Kind::Deafen, deafen)]
      .into_iter()
      .filter_map(|(kind, on)| on.then_some(kind))
      .collect()
}

const CHAT: &str = concat!(
   r#"<path fill="currentColor" d="M12 3C6.5 3 2 6.9 2 11.6c0 2.6 1.4 5 3.6 6.5L5 21.4c-.1.5.4.9.9.7"#,
   r#"l3.9-1.9c.7.1 1.4.2 2.2.2 5.5 0 10-3.9 10-8.7S17.5 3 12 3Z"/>"#,
);
const MIC: &str = concat!(
   r#"<rect fill="currentColor" x="8.5" y="2" width="7" height="13" rx="3.5"/>"#,
   r#"<path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" "#,
   r#"d="M5 11.5a7 7 0 0 0 14 0M12 18.5V22"/>"#,
);
const HEADPHONES: &str = concat!(
   r#"<path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" "#,
   r#"d="M3.5 16v-4a8.5 8.5 0 0 1 17 0v4"/>"#,
   r#"<rect fill="currentColor" x="3" y="13" width="5.5" height="8" rx="2"/>"#,
   r#"<rect fill="currentColor" x="15.5" y="13" width="5.5" height="8" rx="2"/>"#,
);
const SLASH: &str =
   r#"<path stroke="currentColor" stroke-width="2.5" stroke-linecap="round" d="M3 21 21 3"/>"#;

/// A button's icon, struck through when `cut`.
#[must_use]
pub fn icon(kind: Kind, cut: bool) -> String {
   let art = match kind {
      Kind::Chat => CHAT,
      Kind::Mute => MIC,
      Kind::Deafen => HEADPHONES,
   };
   let slash = if cut { SLASH } else { "" };
   format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{art}{slash}</svg>"#)
}

/// How someone stands: on this device, by their own hand, and on the server (mute, deafen)
/// once Discord said so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each one is Discord's own flag")]
pub struct Look {
   pub muted:     bool,
   pub video_off: bool,
   pub self_mute: bool,
   pub self_deaf: bool,
   pub server:    Option<(bool, bool)>,
}

impl Look {
   /// Whether the buttons show them as muted and as deafened.
   #[must_use]
   pub fn standing(self, me: bool, server: bool, disable_video: bool) -> (bool, bool) {
      if server {
         self.server.unwrap_or_default()
      } else if me {
         (self.self_mute, self.self_deaf)
      } else {
         (self.muted, deafened_for_me(self.muted, self.video_off, disable_video))
      }
   }
}

/// The label of a deafen button, from whether they are deafened for you now.
#[must_use]
pub const fn deafen_label(deafened_for_me: bool) -> &'static str {
   if deafened_for_me { "Undeafen for me" } else { "Deafen for me" }
}

/// Which name a person is shown by: both names, only the display name, or only the username.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameShow {
   Both,
   Global,
   Username,
}

/// A person's shown name from their username and display name, the original's way: both are
/// "Display Name / @username", and a missing display name falls back to "@username".
#[must_use]
pub fn display_name(username: &str, global: Option<&str>, show: NameShow) -> String {
   let at = format!("@{username}");
   match show {
      NameShow::Username => at,
      NameShow::Global => global.filter(|name| !name.is_empty()).map_or(at, ToOwned::to_owned),
      NameShow::Both => match global {
         Some(name) if !name.is_empty() => format!("{name} / {at}"),
         _ => at,
      },
   }
}

/// A server mute or deafen to put on (`true`) or take off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerChange {
   Mute(bool),
   Deafen(bool),
}

impl ServerChange {
   /// The two changes that make sense for someone the server has muted or deafened like this.
   #[must_use]
   pub const fn offered(muted: bool, deafened: bool) -> [Self; 2] {
      [Self::Mute(!muted), Self::Deafen(!deafened)]
   }

   #[must_use]
   pub const fn label(self) -> &'static str {
      match self {
         Self::Mute(true) => "Mute for everyone",
         Self::Mute(false) => "Lift server mute",
         Self::Deafen(true) => "Deafen in this server",
         Self::Deafen(false) => "Lift server deafen",
      }
   }

   /// The JSON body of the member change.
   #[must_use]
   pub fn body(self) -> String {
      match self {
         Self::Mute(on) => format!("{{\"mute\":{on}}}"),
         Self::Deafen(on) => format!("{{\"deaf\":{on}}}"),
      }
   }
}

/// Why Discord turned a server mute or deafen down.
#[must_use]
pub fn refusal(status: u16) -> String {
   match status {
      400 | 404 => "they are no longer in voice in this server".to_owned(),
      403 => "you may not do that to them in this server".to_owned(),
      status => format!("Discord said {status}"),
   }
}

/// The box's title.
#[must_use]
pub fn title(count: usize) -> String {
   match count {
      1 => "In your call (1 person)".to_owned(),
      count => format!("In your call ({count} people)"),
   }
}

/// The note under the title.
#[must_use]
pub fn subtitle(hidden: usize) -> String {
   let base = "Mute for me only changes what you hear, on this device.";
   if hidden == 0 { base.to_owned() } else { format!("{base} {hidden} more not shown.") }
}

/// The JSON body that asks Discord for the DM with `user`.
#[must_use]
pub fn dm_body(user: u64) -> String {
   format!("{{\"recipient_id\":\"{user}\"}}")
}

/// Your own (self mute, self deafen) for your row. The server's listing wins over this device's
/// voice engine: it is what everyone else sees, and it keeps fake mute and fake deafen (set
/// by HaloCord Fake Voice and the Stream Deck) on your row after a stream starts or stops.
/// The engine is only used before the server has listed you.
#[must_use]
pub fn own_standing(listed: Option<(bool, bool)>, local: Option<(bool, bool)>) -> Option<(bool, bool)> {
   listed.or(local)
}

/// What the server lists for you after one of your voice state events: forgotten when you
/// leave the call, kept when the event leaves a flag out.
#[must_use]
pub fn listed_after(
   before: Option<(bool, bool)>,
   in_call: bool,
   self_mute: Option<bool>,
   self_deaf: Option<bool>,
) -> Option<(bool, bool)> {
   if !in_call {
      return None;
   }
   match (self_mute, self_deaf, before) {
      (Some(mute), Some(deaf), _) => Some((mute, deaf)),
      (mute, deaf, Some((was_mute, was_deaf))) => Some((mute.unwrap_or(was_mute), deaf.unwrap_or(was_deaf))),
      _ => None,
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   fn person(user: u64, name: &str) -> Person {
      Person {
         user,
         name: name.to_owned(),
         speaking: false,
         muted: false,
         deafened: false,
         video: false,
         streaming: false,
      }
   }

   #[test]
   fn reads_presses() {
      assert_eq!(press(DM_BASE), Some(Press::Dm(0)));
      assert_eq!(press(DM_BASE + 49), Some(Press::Dm(49)));
      assert_eq!(press(DM_BASE + 50), None);
      assert_eq!(press(MUTE_BASE + 3), Some(Press::Mute(3)));
      assert_eq!(press(MUTE_BASE + 50), None);
      assert_eq!(press(NAME_BASE), None);
      assert_eq!(press(SERVER_BASE + 2), Some(Press::Server(2)));
      assert_eq!(press(SERVER_BASE + 50), None);
      assert_eq!(press(DEAFEN_BASE + 1), Some(Press::Deafen(1)));
      assert_eq!(press(DEAFEN_BASE + 50), None);
      assert_eq!(press(5), None);
   }

   #[test]
   fn leaves_out_me_and_sorts() {
      let people = vec![person(3, "zed"), person(1, "Me"), person(2, "amy"), person(2, "amy")];
      let (shown, hidden) = rows(people, Some(1), false);
      assert_eq!(shown.iter().map(|p| p.user).collect::<Vec<_>>(), vec![2, 3]);
      assert_eq!(hidden, 0);
      let people = vec![person(3, "zed"), person(1, "Me"), person(2, "amy")];
      let (shown, _) = rows(people, Some(1), true);
      assert_eq!(shown.iter().map(|p| p.user).collect::<Vec<_>>(), vec![2, 1, 3]);
   }

   #[test]
   fn caps_the_list() {
      let people: Vec<Person> = (0..60).map(|n| person(n + 10, &format!("p{n:02}"))).collect();
      let (shown, hidden) = rows(people, None, false);
      assert_eq!(shown.len(), MOST_SHOWN);
      assert_eq!(hidden, 10);
      assert!(subtitle(hidden).contains("10 more"));
      assert!(!subtitle(0).contains("more"));
   }

   #[test]
   fn describes_people() {
      let mut one = person(1, "Amy");
      assert_eq!(line(&one), "Amy");
      one.speaking = true;
      one.deafened = true;
      one.muted = true;
      one.video = true;
      assert_eq!(line(&one), "Amy (speaking, deafened, camera on)");
      one.streaming = true;
      assert_eq!(status(&one), "speaking, deafened, streaming");
   }

   #[test]
   fn offers_the_opposite_of_what_the_server_has_now() {
      assert_eq!(ServerChange::offered(false, true), [ServerChange::Mute(true), ServerChange::Deafen(false)]);
      assert_eq!(ServerChange::Mute(true).body(), r#"{"mute":true}"#);
      assert_eq!(ServerChange::Deafen(false).body(), r#"{"deaf":false}"#);
      assert_eq!(ServerChange::Deafen(false).label(), "Lift server deafen");
      assert!(refusal(403).contains("may not"));
      assert!(refusal(500).contains("500"));
   }

   #[test]
   fn deafens_for_me_only_with_video_state_when_it_counts() {
      assert!(deafened_for_me(true, true, true));
      assert!(deafened_for_me(true, false, false));
      assert!(!deafened_for_me(true, false, true));
      assert!(!deafened_for_me(false, true, true));
      assert_eq!(deafen_label(true), "Undeafen for me");
      assert_eq!(deafen_label(false), "Deafen for me");
   }

   #[test]
   fn shows_names_the_originals_way() {
      assert_eq!(display_name("amy", Some("Amy A"), NameShow::Both), "Amy A / @amy");
      assert_eq!(display_name("amy", None, NameShow::Both), "@amy");
      assert_eq!(display_name("amy", Some(""), NameShow::Global), "@amy");
      assert_eq!(display_name("amy", Some("Amy A"), NameShow::Username), "@amy");
   }

   #[test]
   fn the_buttons_keep_the_originals_order() {
      assert_eq!(shown(true, true, true), vec![Kind::Chat, Kind::Mute, Kind::Deafen]);
      assert_eq!(shown(false, false, true), vec![Kind::Deafen]);
      assert!(shown(false, false, false).is_empty());
      assert!(icon(Kind::Mute, true).len() > icon(Kind::Mute, false).len());
   }

   #[test]
   fn who_counts_as_muted() {
      let look = Look { muted: true, video_off: true, self_deaf: true, ..Look::default() };
      assert_eq!(look.standing(false, false, true), (true, true));
      assert_eq!(look.standing(true, false, true), (false, true));
      assert_eq!(look.standing(false, true, true), (false, false));
      let look = Look { server: Some((true, false)), ..look };
      assert_eq!(look.standing(false, true, true), (true, false));
   }

   #[test]
   fn words() {
      assert_eq!(mute_label(false), "Mute for me");
      assert_eq!(mute_label(true), "Unmute for me");
      assert_eq!(title(1), "In your call (1 person)");
      assert_eq!(title(3), "In your call (3 people)");
      assert_eq!(placeholder(7), "User 7");
      assert_eq!(dm_body(5), "{\"recipient_id\":\"5\"}");
   }

   #[test]
   fn own_row_keeps_the_listed_fake_mute_over_the_engine() {
      // Fake mute on: the server lists you muted while this device's engine is live.
      assert_eq!(own_standing(Some((true, true)), Some((false, false))), Some((true, true)));
   }

   #[test]
   fn own_row_uses_the_engine_before_any_listing() {
      assert_eq!(own_standing(None, Some((true, false))), Some((true, false)));
      assert_eq!(own_standing(None, None), None);
   }

   #[test]
   fn stream_stop_echo_keeps_fake_mute() {
      // A stream stop sends a full voice state with the faked flags still on.
      let now = listed_after(Some((true, true)), true, Some(true), Some(true));
      assert_eq!(now, Some((true, true)));
      assert_eq!(own_standing(now, Some((false, false))), Some((true, true)));
   }

   #[test]
   fn real_unmute_from_the_server_is_followed() {
      assert_eq!(listed_after(Some((true, true)), true, Some(false), Some(false)), Some((false, false)));
   }

   #[test]
   fn missing_flags_keep_what_was_listed() {
      assert_eq!(listed_after(Some((true, true)), true, None, Some(false)), Some((true, false)));
      assert_eq!(listed_after(None, true, Some(true), None), None);
   }

   #[test]
   fn leaving_the_call_forgets_the_listing() {
      assert_eq!(listed_after(Some((true, true)), false, Some(true), Some(true)), None);
   }
}
