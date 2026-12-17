//! Picking a random voice channel: the original's filters, with no Sunbird calls.

/// How a filter compares the channel's number with the setting.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Operation {
   #[default]
   More,
   Less,
   Equal,
}

impl Operation {
   #[must_use]
   pub const fn holds(self, number: u64, setting: u64) -> bool {
      match self {
         Self::More => number > setting,
         Self::Less => number < setting,
         Self::Equal => number == setting,
      }
   }
}

/// Places a channel without its own limit counts as having.
const NO_LIMIT: u64 = 99;

/// What one person in a voice channel shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Person {
   pub mute:   bool,
   pub deafen: bool,
   pub video:  bool,
   pub stream: bool,
}

/// Which servers count.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Servers {
   #[default]
   All,
   /// Only these, which may be none at all.
   Only(Vec<u64>),
}

impl Servers {
   /// Reads the setting: empty is every server, otherwise every run of digits is a server.
   #[must_use]
   pub fn parse(text: &str) -> Self {
      if text.trim().is_empty() {
         return Self::All;
      }
      let ids = text.split(|c: char| !c.is_ascii_digit()).filter_map(|part| part.parse().ok()).filter(|id| *id > 0);
      Self::Only(ids.collect())
   }

   #[must_use]
   pub fn has(&self, guild: u64) -> bool {
      match self {
         Self::All => true,
         Self::Only(ids) => ids.contains(&guild),
      }
   }
}

/// The filters from the settings page.
#[derive(Clone, Default)]
pub struct Rules {
   pub people:         (Operation, u64),
   pub spaces:         (Operation, u64),
   pub limit:          (Operation, u64),
   /// The states to look for; nobody is looked for while all are off.
   pub wanted:         Person,
   pub include_states: bool,
   pub avoid_states:   bool,
}

/// Whether `people` in a channel with `user_limit` places (0 for no limit) fit the filters, and
/// there is a place left.
#[must_use]
pub fn fits(people: &[Person], user_limit: u64, rules: &Rules) -> bool {
   let count = people.len() as u64;
   if user_limit > 0 && count >= user_limit {
      return false;
   }
   let limit = if user_limit == 0 { NO_LIMIT } else { user_limit };
   let spaces = limit.saturating_sub(count);
   if !rules.spaces.0.holds(spaces, rules.spaces.1)
      || !rules.people.0.holds(count, rules.people.1)
      || !rules.limit.0.holds(limit, rules.limit.1)
   {
      return false;
   }
   let wanted = rules.wanted;
   if wanted == Person::default() {
      return true;
   }
   let found = people.iter().any(|person| {
      (!wanted.mute || person.mute)
         && (!wanted.deafen || person.deafen)
         && (!wanted.video || person.video)
         && (!wanted.stream || person.stream)
   });
   (!rules.include_states || found) && (!rules.avoid_states || !found)
}

pub const CONNECT: u64 = 1 << 20;
const ADMINISTRATOR: u64 = 1 << 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overwrite {
   pub id:     u64,
   /// 1 for a person, 0 for a role.
   pub kind:   u64,
   pub allow:  u64,
   pub deny:   u64,
}

/// A server's side of the permission sum: its owner, your roles there and what each role allows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Server {
   pub owner:    Option<u64>,
   pub afk:      Option<u64>,
   pub my_roles: Vec<u64>,
   /// Every role's ID and permissions. The role with the server's own ID is `@everyone`.
   pub roles:    Vec<(u64, u64)>,
}

/// Whether `me` may join a channel with `overwrites`, in Discord's own order: the roles, then
/// the channel's @everyone, role and personal overwrites.
#[must_use]
pub fn may_connect(me: u64, guild: u64, server: &Server, overwrites: &[Overwrite]) -> bool {
   if server.owner == Some(me) {
      return true;
   }
   let mine = |id: u64| server.my_roles.contains(&id);
   let mut allowed = server
      .roles
      .iter()
      .filter(|(id, _)| *id == guild || mine(*id))
      .fold(0, |all, (_, permissions)| all | permissions);
   if allowed & ADMINISTRATOR != 0 {
      return true;
   }
   for over in overwrites.iter().filter(|over| over.kind != 1 && over.id == guild) {
      allowed = (allowed & !over.deny) | over.allow;
   }
   let (allow, deny) = overwrites
      .iter()
      .filter(|over| over.kind != 1 && over.id != guild && mine(over.id))
      .fold((0, 0), |(allow, deny), over| (allow | over.allow, deny | over.deny));
   allowed = (allowed & !deny) | allow;
   for over in overwrites.iter().filter(|over| over.kind == 1 && over.id == me) {
      allowed = (allowed & !over.deny) | over.allow;
   }
   allowed & CONNECT != 0
}

/// Puts `items` in a random order chosen by `seed`.
pub fn shuffle<T>(items: &mut [T], seed: u64) {
   let mut state = seed;
   for at in (1..items.len()).rev() {
      state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
      let to = usize::try_from(mix(state) % (at as u64 + 1)).unwrap_or(0);
      items.swap(at, to);
   }
}

/// Spreads a clock reading so nearby seeds land far apart.
const fn mix(mut value: u64) -> u64 {
   value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
   value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
   value ^ (value >> 31)
}

/// A shortcut such as Control+Shift+R: the key, then whether Ctrl, Shift and Alt are held.
/// None when it has no key, two keys, or neither Ctrl nor Alt.
#[must_use]
pub fn parse_keys(text: &str) -> Option<(String, bool, bool, bool)> {
   let (mut key, mut ctrl, mut shift, mut alt) = (String::new(), false, false, false);
   for part in text.split('+').map(str::trim).filter(|part| !part.is_empty()) {
      match part.to_ascii_lowercase().as_str() {
         "ctrl" | "control" | "cmd" | "command" => ctrl = true,
         "shift" => shift = true,
         "alt" | "option" => alt = true,
         _ if key.is_empty() => key = part.to_ascii_uppercase(),
         _ => return None,
      }
   }
   (!key.is_empty() && (ctrl || alt)).then_some((key, ctrl, shift, alt))
}

#[cfg(test)]
mod tests {
   use super::*;

   const QUIET: Person = Person { mute: false, deafen: false, video: false, stream: false };

   fn defaults() -> Rules {
      Rules {
         people: (Operation::More, 3),
         spaces: (Operation::More, 3),
         limit: (Operation::More, 5),
         ..Rules::default()
      }
   }

   #[test]
   fn reads_servers() {
      assert_eq!(Servers::parse(" "), Servers::All);
      assert_eq!(Servers::parse("__NONE__"), Servers::Only(Vec::new()));
      assert_eq!(Servers::parse("/12/34"), Servers::Only(vec![12, 34]));
      assert!(Servers::parse("12, 34").has(34));
      assert!(!Servers::parse("__NONE__").has(34));
   }

   #[test]
   fn default_filters_match_the_original() {
      let rules = defaults();
      assert!(fits(&[QUIET; 4], 0, &rules));
      assert!(!fits(&[QUIET; 3], 0, &rules));
      assert!(fits(&[QUIET; 4], 8, &rules));
      assert!(!fits(&[QUIET; 4], 7, &rules));
      assert!(!fits(&[QUIET; 8], 8, &rules));
   }

   #[test]
   fn operations() {
      assert!(Operation::Less.holds(2, 3) && !Operation::Less.holds(3, 3));
      assert!(Operation::Equal.holds(3, 3) && !Operation::Equal.holds(4, 3));
   }

   #[test]
   fn states_must_hold_for_one_person() {
      let muted = Person { mute: true, ..QUIET };
      let live = Person { stream: true, ..QUIET };
      let both = Person { mute: true, stream: true, ..QUIET };
      let mut rules = Rules { wanted: both, include_states: true, ..defaults() };
      assert!(!fits(&[muted, live, QUIET, QUIET], 0, &rules));
      assert!(fits(&[both, QUIET, QUIET, QUIET], 0, &rules));
      rules.include_states = false;
      assert!(fits(&[muted, live, QUIET, QUIET], 0, &rules));
      rules.avoid_states = true;
      assert!(!fits(&[both, QUIET, QUIET, QUIET], 0, &rules));
   }

   #[test]
   fn connect_permission() {
      let server = Server { owner: Some(9), afk: None, my_roles: vec![5], roles: vec![(1, CONNECT), (5, 0)] };
      let deny = Overwrite { id: 1, kind: 0, allow: 0, deny: CONNECT };
      assert!(may_connect(2, 1, &server, &[]));
      assert!(!may_connect(2, 1, &server, &[deny]));
      assert!(may_connect(9, 1, &server, &[deny]));
      assert!(may_connect(2, 1, &server, &[deny, Overwrite { id: 5, kind: 0, allow: CONNECT, deny: 0 }]));
      let own = Overwrite { id: 2, kind: 1, allow: 0, deny: CONNECT };
      assert!(!may_connect(2, 1, &server, &[own]));
      let admin = Server { roles: vec![(1, 0), (5, 8)], ..server };
      assert!(may_connect(2, 1, &admin, &[deny, own]));
   }

   #[test]
   fn shuffle_keeps_everything_and_moves_the_first() {
      let mut first = [false; 3];
      for seed in 0..40 {
         let mut items = [0, 1, 2];
         shuffle(&mut items, seed * 1000);
         first[items[0]] = true;
         items.sort_unstable();
         assert_eq!(items, [0, 1, 2]);
      }
      assert_eq!(first, [true; 3]);
   }

   #[test]
   fn reads_shortcuts() {
      assert_eq!(parse_keys("Control+Shift+R"), Some(("R".to_owned(), true, true, false)));
      assert_eq!(parse_keys("Shift+R"), None);
      assert_eq!(parse_keys("Ctrl+A+B"), None);
   }
}
