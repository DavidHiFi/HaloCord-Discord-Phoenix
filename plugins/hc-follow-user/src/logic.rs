//! What to do when the person you follow moves, and who the panel lists.

const CONNECT: u64 = 1 << 20;
const MOVE_MEMBERS: u64 = 1 << 24;

/// A voice channel: its server (0 for a DM or group call) and its id.
pub type Place = (u64, u64);

/// What a trigger asks for, from where the two of you are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
   Join(Place),
   /// You already share their channel.
   Together,
   /// They left voice and you go too.
   Leave,
   /// They left voice and you stay.
   Left,
   /// Neither of you is in voice.
   Nowhere,
}

/// The step for someone sitting in `theirs` while you sit in `mine`.
#[must_use]
pub fn step(theirs: Option<Place>, mine: Option<u64>, leave: bool) -> Step {
   match theirs {
      Some((_, channel)) if mine == Some(channel) => Step::Together,
      Some(place) => Step::Join(place),
      None if mine.is_none() => Step::Nowhere,
      None if leave => Step::Leave,
      None => Step::Left,
   }
}

/// Why a channel can't be joined.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shut {
   Full,
   NotAllowed,
}

/// Whether a channel with `people` of `limit` seats (0 for no limit) lets you in with
/// `permissions`. Unknown permissions leave the answer to Discord.
#[must_use]
pub fn shut(permissions: Option<u64>, people: usize, limit: u64) -> Option<Shut> {
   let permissions = permissions?;
   if limit != 0 && people as u64 >= limit && permissions & MOVE_MEMBERS == 0 {
      return Some(Shut::Full);
   }
   (permissions & CONNECT == 0).then_some(Shut::NotAllowed)
}

/// The settings that decide what happens on its own.
#[derive(Clone, Copy, Default)]
#[expect(clippy::struct_excessive_bools, reason = "one per setting")]
pub struct Rules {
   pub manual:    bool,
   /// Only follow while you are in voice yourself.
   pub in_only:   bool,
   pub move_back: bool,
   pub snipe:     bool,
   pub freed:     bool,
}

/// Someone changing voice channels.
#[derive(Clone, Copy)]
pub struct Move {
   pub user: u64,
   pub old:  Option<u64>,
   pub new:  Option<u64>,
}

/// Who is where once the move is done.
#[derive(Clone, Copy)]
pub struct Scene {
   pub me:     u64,
   pub target: u64,
   /// The channel you sit in.
   pub mine:   Option<u64>,
   /// The channel the followed person sits in.
   pub theirs: Option<u64>,
   /// How many still sit in the channel that was left, and its limit.
   pub people: usize,
   pub limit:  u64,
}

/// What a move sets off without a click.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Auto {
   /// Go to the followed person, or leave when they are gone.
   Follow,
   /// A full channel has one free seat: go, unless you could have joined it full anyway.
   Freed,
}

#[must_use]
pub fn auto(moved: Move, scene: Scene, rules: Rules) -> Option<Auto> {
   if rules.manual || moved.old == moved.new || (rules.in_only && scene.mine.is_none()) {
      return None;
   }
   let me = moved.user == scene.me;
   if rules.move_back && me && moved.old.is_some() && moved.new.is_some() {
      return Some(Auto::Follow);
   }
   if moved.user == scene.target {
      return Some(Auto::Follow);
   }
   let their_channel_lost_one = !me
      && moved.new.is_none()
      && moved.old.is_some()
      && moved.old != scene.mine
      && moved.old == scene.theirs;
   if !their_channel_lost_one {
      return None;
   }
   if rules.snipe {
      return Some(Auto::Follow);
   }
   (rules.freed && scene.limit > 0 && scene.people as u64 == scene.limit - 1).then_some(Auto::Freed)
}

/// The user ID saved in the setting, if it holds one.
#[must_use]
pub fn followed(text: &str) -> Option<u64> {
   text.trim().parse().ok().filter(|id| *id > 0)
}

/// The pinned user IDs, saved as a JSON list of strings.
#[must_use]
pub fn pins(text: &str) -> Vec<u64> {
   let mut out = Vec::new();
   for id in text.split(|ch: char| !ch.is_ascii_digit()).filter_map(followed) {
      if !out.contains(&id) {
         out.push(id);
      }
   }
   out
}

/// Adds `id` to the pins, or takes it out.
#[must_use]
pub fn toggle_pin(text: &str, id: u64) -> String {
   let mut list = pins(text);
   if let Some(at) = list.iter().position(|pin| *pin == id) {
      list.remove(at);
   } else {
      list.push(id);
   }
   let list: Vec<String> = list.iter().map(|pin| format!("\"{pin}\"")).collect();
   format!("[{}]", list.join(","))
}

/// Discord's picture for someone, `size` pixels across.
#[must_use]
pub fn avatar(id: u64, hash: &str, size: u32) -> String {
   if hash.is_empty() {
      format!("https://cdn.discordapp.com/embed/avatars/{}.png", (id >> 22) % 6)
   } else {
      format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png?size={size}")
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   const ME: u64 = 1;
   const THEM: u64 = 2;
   const OTHER: u64 = 3;

   fn scene(mine: Option<u64>, theirs: Option<u64>) -> Scene {
      Scene { me: ME, target: THEM, mine, theirs, people: 4, limit: 5 }
   }

   fn went(user: u64, old: Option<u64>, new: Option<u64>) -> Move {
      Move { user, old, new }
   }

   #[test]
   fn steps() {
      assert_eq!(step(Some((7, 10)), None, false), Step::Join((7, 10)));
      assert_eq!(step(Some((7, 10)), Some(10), true), Step::Together);
      assert_eq!(step(None, Some(10), true), Step::Leave);
      assert_eq!(step(None, Some(10), false), Step::Left);
      assert_eq!(step(None, None, true), Step::Nowhere);
   }

   #[test]
   fn full_channels_need_move_members() {
      assert_eq!(shut(Some(CONNECT), 5, 5), Some(Shut::Full));
      assert_eq!(shut(Some(CONNECT | MOVE_MEMBERS), 5, 5), None);
      assert_eq!(shut(Some(CONNECT), 5, 0), None);
      assert_eq!(shut(Some(0), 0, 0), Some(Shut::NotAllowed));
      assert_eq!(shut(None, 5, 5), None);
   }

   #[test]
   fn follows_them() {
      let rules = Rules::default();
      assert_eq!(auto(went(THEM, None, Some(10)), scene(None, Some(10)), rules), Some(Auto::Follow));
      assert_eq!(auto(went(THEM, Some(10), None), scene(Some(10), None), rules), Some(Auto::Follow));
      assert_eq!(auto(went(OTHER, None, Some(10)), scene(None, Some(10)), rules), None);
      let manual = Rules { manual: true, ..rules };
      assert_eq!(auto(went(THEM, None, Some(10)), scene(None, Some(10)), manual), None);
      let in_only = Rules { in_only: true, ..rules };
      assert_eq!(auto(went(THEM, None, Some(10)), scene(None, Some(10)), in_only), None);
      assert_eq!(auto(went(THEM, None, Some(10)), scene(Some(4), Some(10)), in_only), Some(Auto::Follow));
   }

   #[test]
   fn moves_back() {
      let rules = Rules { move_back: true, ..Rules::default() };
      assert_eq!(auto(went(ME, Some(10), Some(11)), scene(Some(11), Some(10)), rules), Some(Auto::Follow));
      assert_eq!(auto(went(ME, None, Some(11)), scene(Some(11), Some(10)), rules), None);
      assert_eq!(auto(went(ME, Some(10), Some(11)), scene(Some(11), Some(10)), Rules::default()), None);
   }

   #[test]
   fn takes_a_freed_seat() {
      let left = went(OTHER, Some(10), None);
      let freed = Rules { freed: true, ..Rules::default() };
      assert_eq!(auto(left, scene(None, Some(10)), freed), Some(Auto::Freed));
      assert_eq!(auto(left, Scene { people: 3, ..scene(None, Some(10)) }, freed), None);
      assert_eq!(auto(left, Scene { limit: 0, ..scene(None, Some(10)) }, freed), None);
      assert_eq!(auto(left, scene(Some(10), Some(10)), freed), None);
      assert_eq!(auto(left, scene(None, Some(12)), freed), None);
      let snipe = Rules { snipe: true, ..Rules::default() };
      assert_eq!(auto(left, Scene { people: 1, ..scene(None, Some(10)) }, snipe), Some(Auto::Follow));
   }

   #[test]
   fn reads_the_settings() {
      assert_eq!(followed(" 123 "), Some(123));
      assert_eq!(followed("0"), None);
      assert_eq!(followed("abc"), None);
      assert_eq!(pins(r#"["12","34","12"]"#), vec![12, 34]);
      assert_eq!(pins("[]"), Vec::<u64>::new());
      assert_eq!(toggle_pin(r#"["12"]"#, 34), r#"["12","34"]"#);
      assert_eq!(toggle_pin(r#"["12","34"]"#, 12), r#"["34"]"#);
   }
}
