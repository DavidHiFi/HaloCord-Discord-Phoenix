//! What the rows on a person's menu say and do, and what to say after.

/// What a row asks the voice engine for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
   Mute,
   Unmute,
   Deafen,
   Undeafen,
   Chat,
}

impl Action {
   /// The tag the row gets, fixed per action so a row keeps its meaning when
   /// another setting hides a row above it.
   #[must_use]
   pub const fn tag(self) -> u32 {
      match self {
         Self::Mute => 1,
         Self::Unmute => 2,
         Self::Deafen => 3,
         Self::Undeafen => 4,
         Self::Chat => 5,
      }
   }

   /// The action a tag stands for, if any.
   #[must_use]
   pub const fn from_tag(tag: u32) -> Option<Self> {
      Some(match tag {
         1 => Self::Mute,
         2 => Self::Unmute,
         3 => Self::Deafen,
         4 => Self::Undeafen,
         5 => Self::Chat,
         _ => return None,
      })
   }

   /// Whether the row shows for `me`: the message row is for other people,
   /// and the mute and deafen rows work on yourself too.
   #[must_use]
   pub const fn visible(self, me: bool) -> bool {
      match self {
         Self::Chat => !me,
         Self::Mute | Self::Unmute | Self::Deafen | Self::Undeafen => true,
      }
   }

   /// What pressing the row does on `me`. Muting and deafening yourself goes
   /// through the account's own calls, not the per-person ones.
   #[must_use]
   pub const fn on(self, me: bool) -> Effect {
      match (self, me) {
         (Self::Mute, true) => Effect::SelfMute,
         (Self::Unmute, true) => Effect::SelfUnmute,
         (Self::Deafen, true) => Effect::SelfDeafen,
         (Self::Undeafen, true) => Effect::SelfUndeafen,
         (Self::Mute, false) => Effect::Mute,
         (Self::Unmute, false) => Effect::Unmute,
         (Self::Deafen, false) => Effect::Deafen,
         (Self::Undeafen, false) => Effect::Undeafen,
         (Self::Chat, _) => Effect::Chat,
      }
   }
}

/// What pressing a row does, for yourself or for someone else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
   Mute,
   Unmute,
   Deafen,
   Undeafen,
   Chat,
   SelfMute,
   SelfUnmute,
   SelfDeafen,
   SelfUndeafen,
}

/// A row on the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
   pub tag:    u32,
   pub label:  String,
   pub action: Action,
}

/// Which rows the settings ask for, in the order they show.
#[must_use]
pub fn rows(
   mute: bool,
   deafen: bool,
   chat: bool,
   mute_label: &str,
   unmute_label: &str,
   deafen_label: &str,
   undeafen_label: &str,
   chat_label: &str,
) -> Vec<Row> {
   let mut rows = Vec::with_capacity(5);
   if mute {
      rows.extend([
         Row { tag: Action::Mute.tag(), label: mute_label.to_owned(), action: Action::Mute },
         Row { tag: Action::Unmute.tag(), label: unmute_label.to_owned(), action: Action::Unmute },
      ]);
   }
   if deafen {
      rows.extend([
         Row { tag: Action::Deafen.tag(), label: deafen_label.to_owned(), action: Action::Deafen },
         Row {
            tag:    Action::Undeafen.tag(),
            label:  undeafen_label.to_owned(),
            action: Action::Undeafen,
         },
      ]);
   }
   if chat {
      rows.push(Row {
         tag:    Action::Chat.tag(),
         label:  chat_label.to_owned(),
         action: Action::Chat,
      });
   }
   rows
}

/// The body Discord's open-a-DM request takes.
#[must_use]
pub fn open_body(user: u64) -> String {
   format!("{{\"recipient_id\":\"{user}\"}}")
}

/// What to say after a change worked.
#[must_use]
pub const fn note(action: Effect) -> &'static str {
   match action {
      Effect::Mute | Effect::SelfMute => "Muted for you",
      Effect::Unmute | Effect::SelfUnmute => "Unmuted for you",
      Effect::Deafen | Effect::SelfDeafen => "Deafened for you",
      Effect::Undeafen | Effect::SelfUndeafen => "Undeafened for you",
      Effect::Chat => "Opening your DMs",
   }
}

/// What to say when it did not work.
#[must_use]
pub const fn failed(action: Effect) -> &'static str {
   match action {
      Effect::Mute | Effect::SelfMute => "Could not mute",
      Effect::Unmute | Effect::SelfUnmute => "Could not unmute",
      Effect::Deafen | Effect::SelfDeafen => "Could not deafen",
      Effect::Undeafen | Effect::SelfUndeafen => "Could not undeafen",
      Effect::Chat => "Could not open the DM",
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   const LABELS: (&str, &str, &str, &str, &str) = ("Mute", "Unmute", "Deafen", "Undeafen", "Message");

   fn all() -> Vec<Row> {
      rows(true, true, true, LABELS.0, LABELS.1, LABELS.2, LABELS.3, LABELS.4)
   }

   #[test]
   fn nothing_when_every_row_is_off() {
      assert_eq!(rows(false, false, false, "M", "U", "D", "E", "C"), Vec::new());
   }

   #[test]
   fn tags_belong_to_actions_not_positions() {
      let rows = all();
      assert_eq!(rows.iter().map(|row| row.tag).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
      // With the mute rows off the deafen rows keep their own tags.
      let deafen_only = rows_of(false, true, false);
      assert_eq!(deafen_only[0].tag, 3);
      assert_eq!(Action::from_tag(deafen_only[0].tag), Some(Action::Deafen));
   }

   fn rows_of(mute: bool, deafen: bool, chat: bool) -> Vec<Row> {
      rows(mute, deafen, chat, "M", "U", "D", "E", "C")
   }

   #[test]
   fn each_setting_adds_its_rows() {
      assert_eq!(rows_of(true, false, false).len(), 2);
      assert_eq!(rows_of(false, true, false)[0].action, Action::Deafen);
      assert_eq!(rows_of(false, false, true)[0].label, "C");
   }

   #[test]
   fn every_tag_round_trips() {
      for tag in 1..=5 {
         let action = Action::from_tag(tag).expect("a tag");
         assert_eq!(action.tag(), tag);
      }
      assert_eq!(Action::from_tag(0), None);
      assert_eq!(Action::from_tag(6), None);
   }

   #[test]
   fn the_chat_row_is_for_others_alone() {
      assert!(Action::Chat.visible(false));
      assert!(!Action::Chat.visible(true));
      assert!(Action::Mute.visible(true));
   }

   #[test]
   fn yourEffectgoes_through_the_account_calls() {
      assert_eq!(Action::Mute.on(true), Effect::SelfMute);
      assert_eq!(Action::Undeafen.on(true), Effect::SelfUndeafen);
      assert_eq!(Action::Mute.on(false), Effect::Mute);
      assert_eq!(Action::Chat.on(true), Effect::Chat);
   }

   #[test]
   fn the_dm_body_names_the_one_recipient() {
      assert_eq!(open_body(42), "{\"recipient_id\":\"42\"}");
   }

   #[test]
   fn notes_name_the_change() {
      assert_eq!(note(Effect::Mute), "Muted for you");
      assert_eq!(note(Effect::Undeafen), "Undeafened for you");
      assert_eq!(failed(Effect::Chat), "Could not open the DM");
   }
}

