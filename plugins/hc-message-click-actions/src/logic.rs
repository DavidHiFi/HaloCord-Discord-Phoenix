//! Which double-click action a message gets.

/// What a double click starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
   Reply,
   Edit,
}

/// Your own message is edited, someone else's is replied to, each only while its setting is on.
pub const fn action(own: bool, reply: bool, edit_own: bool) -> Option<Action> {
   if own {
      if edit_own { Some(Action::Edit) } else { None }
   } else if reply {
      Some(Action::Reply)
   } else {
      None
   }
}

#[cfg(test)]
mod tests {
   use super::{
      Action,
      action,
   };

   #[test]
   fn own_messages_edit() {
      assert_eq!(action(true, true, true), Some(Action::Edit));
      assert_eq!(action(true, true, false), None);
   }

   #[test]
   fn other_messages_reply() {
      assert_eq!(action(false, true, true), Some(Action::Reply));
      assert_eq!(action(false, false, true), None);
   }

   #[test]
   fn every_combination_is_one_of_the_three() {
      for own in [false, true] {
         for reply in [false, true] {
            for edit in [false, true] {
               let got = action(own, reply, edit);
               match (own, got) {
                  (true, Some(Action::Edit)) if edit => {},
                  (true, None) if !edit => {},
                  (false, Some(Action::Reply)) if reply => {},
                  (false, None) if !reply => {},
                  other => panic!("unexpected {other:?} for own={own} reply={reply} edit={edit}"),
               }
            }
         }
      }
   }
}
