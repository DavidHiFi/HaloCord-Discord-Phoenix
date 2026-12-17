//! Solo groups, and how loud each person in the call is while someone is soloed.

/// A named group of people soloed together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
   pub id:     String,
   pub name:   String,
   pub users:  Vec<u64>,
   /// How loud its people are while it is soloed, in percent.
   pub volume: u32,
}

/// Who is soloed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
   User(u64),
   Group(String),
}

/// How someone should sound. `volume` is in percent, and `None` leaves it as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
   pub muted:  bool,
   pub volume: Option<u32>,
}

/// The three empty groups a new setup starts with.
#[must_use]
pub fn defaults(now: u64) -> Vec<Group> {
   (1..=3)
      .map(|number| Group {
         id:     format!("default-{now}-{number}"),
         name:   format!("Group {number}"),
         users:  Vec::new(),
         volume: 100,
      })
      .collect()
}

/// Puts `user` into the group `id`, or takes them out of it.
pub fn place(groups: &mut [Group], id: &str, user: u64, inside: bool) {
   let Some(group) = groups.iter_mut().find(|group| group.id == id) else {
      return;
   };
   group.users.retain(|&other| other != user);
   if inside {
      group.users.push(user);
   }
}

/// How `user` should sound while `target` is soloed. `background` is the volume of everyone who
/// is not, and 0 mutes them.
#[must_use]
pub fn sound(user: u64, target: &Target, groups: &[Group], friend: bool, background: u32) -> Sound {
   let kept = match target {
      Target::User(soloed) => (*soloed == user).then_some(100),
      Target::Group(id) => groups
         .iter()
         .find(|group| group.id == *id && group.users.contains(&user))
         .map(|group| group.volume),
   };
   match kept.or_else(|| friend.then_some(100)) {
      Some(volume) => Sound { muted: false, volume: Some(volume) },
      None if background == 0 => Sound { muted: true, volume: None },
      None => Sound { muted: false, volume: Some(background) },
   }
}

/// A whole percent from a slider, no higher than `most`.
#[must_use]
pub fn percent(value: &str, most: u32) -> Option<u32> {
   let value = value.trim().parse::<f64>().ok().filter(|value| value.is_finite())?;
   let value = value.round().clamp(0.0, f64::from(most));
   (0..=most).find(|&whole| f64::from(whole) >= value)
}

#[cfg(test)]
mod tests {
   use super::*;

   fn groups() -> Vec<Group> {
      let mut groups = defaults(5);
      place(&mut groups, "default-5-1", 11, true);
      groups[0].volume = 140;
      groups
   }

   #[test]
   fn three_groups_to_start_with() {
      let groups = defaults(5);
      let names: Vec<_> = groups.iter().map(|group| group.name.as_str()).collect();
      assert_eq!(names, ["Group 1", "Group 2", "Group 3"]);
      assert!(groups.iter().all(|group| group.users.is_empty() && group.volume == 100));
   }

   #[test]
   fn people_are_in_a_group_once() {
      let mut groups = groups();
      place(&mut groups, "default-5-1", 11, true);
      assert_eq!(groups[0].users, [11]);
      place(&mut groups, "default-5-1", 11, false);
      assert!(groups[0].users.is_empty());
      place(&mut groups, "gone", 11, true);
      assert!(groups.iter().all(|group| group.users.is_empty()));
   }

   #[test]
   fn only_the_soloed_person_is_heard() {
      let target = Target::User(11);
      assert_eq!(sound(11, &target, &[], false, 0), Sound { muted: false, volume: Some(100) });
      assert_eq!(sound(12, &target, &[], false, 0), Sound { muted: true, volume: None });
      assert_eq!(sound(12, &target, &[], false, 30), Sound { muted: false, volume: Some(30) });
   }

   #[test]
   fn groups_use_their_own_volume_and_friends_stay_normal() {
      let target = Target::Group("default-5-1".to_owned());
      assert_eq!(sound(11, &target, &groups(), true, 0).volume, Some(140));
      assert_eq!(sound(12, &target, &groups(), true, 0), Sound { muted: false, volume: Some(100) });
      assert!(sound(12, &target, &groups(), false, 0).muted);
   }

   #[test]
   fn sliders_read_as_whole_percents() {
      assert_eq!(percent("85.0", 200), Some(85));
      assert_eq!(percent("84.6", 200), Some(85));
      assert_eq!(percent("999", 200), Some(200));
      assert_eq!(percent("-3", 200), Some(0));
      assert_eq!(percent("x", 200), None);
   }
}
