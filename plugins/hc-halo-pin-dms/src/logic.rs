//! The pinned DMs list, how it is saved, and the `/pinned` answer, with no
//! Sunbird calls, so it tests on the host.

/// The storage key for `account`'s pins.
#[must_use]
pub fn key(account: u64) -> String {
   format!("pins:{account}")
}

/// Pinned DM channel ids from saved JSON, an array of id strings or numbers, in pin order,
/// without repeats. Anything else reads as no pins.
#[must_use]
pub fn parse_pins(json: &str) -> Vec<u64> {
   let inner = json.trim().strip_prefix('[').and_then(|rest| rest.strip_suffix(']')).unwrap_or("");
   let mut pins = Vec::new();
   for item in inner.split(',') {
      let item = item.trim().trim_matches('"');
      if let Ok(id) = item.parse::<u64>()
         && id > 0
         && !pins.contains(&id)
      {
         pins.push(id);
      }
   }
   pins
}

/// `pins` as saved JSON: an array of id strings, as Discord writes ids.
#[must_use]
pub fn pins_json(pins: &[u64]) -> String {
   let items: Vec<String> = pins.iter().map(|id| format!("\"{id}\"")).collect();
   format!("[{}]", items.join(","))
}

/// Adds `channel` at the end of `pins`. False when it was pinned already.
pub fn pin(pins: &mut Vec<u64>, channel: u64) -> bool {
   if pins.contains(&channel) {
      return false;
   }
   pins.push(channel);
   true
}

/// Takes `channel` out of `pins`. False when it was not pinned.
pub fn unpin(pins: &mut Vec<u64>, channel: u64) -> bool {
   let before = pins.len();
   pins.retain(|pinned| *pinned != channel);
   pins.len() != before
}

#[derive(Clone, Copy)]
pub enum PinAction {
   Pin,
   Unpin,
   Up,
   Down,
}

impl PinAction {
   #[must_use]
   pub fn parse(action: &str) -> Option<Self> {
      match action.trim().to_ascii_lowercase().as_str() {
         "pin" => Some(Self::Pin),
         "unpin" => Some(Self::Unpin),
         "up" => Some(Self::Up),
         "down" => Some(Self::Down),
         _ => None,
      }
   }

   #[must_use]
   pub fn available(self, pins: &[u64], channel: u64) -> bool {
      let index = pins.iter().position(|&id| id == channel);
      match self {
         Self::Pin => index.is_none(),
         Self::Unpin => index.is_some(),
         Self::Up => index.is_some_and(|index| index > 0),
         Self::Down => index.is_some_and(|index| index + 1 < pins.len()),
      }
   }

   pub fn apply(self, pins: &mut Vec<u64>, channel: u64) -> bool {
      let direction = match self {
         Self::Pin => return pin(pins, channel),
         Self::Unpin => return unpin(pins, channel),
         Self::Up => -1,
         Self::Down => 1,
      };
      let Some(index) = pins.iter().position(|&id| id == channel) else { return false };
      let Some(next) = index.checked_add_signed(direction).filter(|&next| next < pins.len()) else { return false };
      pins.swap(index, next);
      true
   }
}

#[must_use]
pub fn is_dm(kind: Option<u64>) -> bool {
   matches!(kind, Some(1 | 3))
}

/// What `/pinned` knows of one pinned DM.
pub struct Entry {
   pub channel: u64,
   /// The other person in a one-to-one DM.
   pub user:    Option<u64>,
   /// A group DM's name, when it has one.
   pub name:    Option<String>,
}

/// The `/pinned` answer: a line per pinned DM with the link that opens it.
#[must_use]
pub fn reply(entries: &[Entry]) -> String {
   if entries.is_empty() {
      return "No pinned DMs yet. Right-click someone you have a DM with and pick Pin DM.".to_owned();
   }
   let mut lines = vec![format!("📌 Pinned DMs ({})", entries.len())];
   for entry in entries {
      let who = match (entry.user, entry.name.as_deref()) {
         (Some(user), _) => format!("<@{user}>"),
         (None, Some(name)) if !name.trim().is_empty() => name.trim().to_owned(),
         (None, _) => "Group DM".to_owned(),
      };
      lines.push(format!("{who}: https://discord.com/channels/@me/{}", entry.channel));
   }
   lines.join("\n")
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn saved_pins_round_trip() {
      let pins = vec![30, 10, 20];
      assert_eq!(pins_json(&pins), r#"["30","10","20"]"#);
      assert_eq!(parse_pins(&pins_json(&pins)), pins);
      assert_eq!(parse_pins(r#"[ "5", 6, "5", "x", 0 ]"#), vec![5, 6]);
      assert!(parse_pins("null").is_empty());
      assert!(parse_pins("[]").is_empty());
      assert_eq!(key(7), "pins:7");
   }

   #[test]
   fn pin_and_unpin_keep_order() {
      let mut pins = vec![1, 2];
      assert!(pin(&mut pins, 3));
      assert!(!pin(&mut pins, 2));
      assert_eq!(pins, vec![1, 2, 3]);
      assert!(unpin(&mut pins, 2));
      assert!(!unpin(&mut pins, 9));
      assert_eq!(pins, vec![1, 3]);
   }

   #[test]
   fn manual_order_moves_one_place_and_persists() {
      let mut pins = vec![11, 22, 33];
      assert!(!PinAction::Up.available(&pins, 11));
      assert!(!PinAction::Up.apply(&mut pins, 11));
      assert!(!PinAction::Down.available(&pins, 33));
      assert!(!PinAction::Down.apply(&mut pins, 33));
      assert!(!PinAction::Up.apply(&mut pins, 44));
      assert!(PinAction::Up.available(&pins, 22));
      assert!(PinAction::Up.apply(&mut pins, 22));
      assert_eq!(pins, vec![22, 11, 33]);
      assert!(PinAction::Down.available(&pins, 11));
      assert!(PinAction::Down.apply(&mut pins, 11));
      assert_eq!(parse_pins(&pins_json(&pins)), vec![22, 33, 11]);
   }

   #[test]
   fn command_can_pin_and_unpin_a_group_dm() {
      assert!(is_dm(Some(1)));
      assert!(is_dm(Some(3)));
      assert!(!is_dm(Some(0)));
      assert!(!is_dm(Some(2)));
      assert!(!is_dm(None));

      let mut pins = vec![11];
      let pin_group = PinAction::parse(" Pin ").unwrap();
      assert!(pin_group.available(&pins, 22));
      assert!(pin_group.apply(&mut pins, 22));
      assert!(!pin_group.available(&pins, 22));
      assert!(!pin_group.apply(&mut pins, 22));
      let unpin_group = PinAction::parse("unpin").unwrap();
      assert!(unpin_group.available(&pins, 22));
      assert!(unpin_group.apply(&mut pins, 22));
      assert_eq!(pins, vec![11]);
      assert!(PinAction::parse("remove").is_none());
   }

   #[test]
   fn reply_lists_links() {
      let entries = [
         Entry { channel: 11, user: Some(5), name: None },
         Entry { channel: 12, user: None, name: Some("Squad".to_owned()) },
         Entry { channel: 13, user: None, name: None },
      ];
      assert_eq!(
         reply(&entries),
         "📌 Pinned DMs (3)\n<@5>: https://discord.com/channels/@me/11\nSquad: https://discord.com/channels/@me/12\nGroup DM: https://discord.com/channels/@me/13"
      );
      assert!(reply(&[]).starts_with("No pinned DMs"));
   }
}
