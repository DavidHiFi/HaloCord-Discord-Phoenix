/// The author to mention when the message belongs to the open chat.
#[must_use]
pub fn mention_target(
   message_channel: Option<u64>,
   open_channel: Option<u64>,
   author: Option<u64>,
   bot: bool,
   include_bots: bool,
) -> Option<u64> {
   if open_channel == Some(message_channel?) && (include_bots || !bot) {
      author
   } else {
      None
   }
}

#[cfg(test)]
mod tests {
   use super::mention_target;

   #[test]
   fn only_mentions_an_author_in_the_open_chat() {
      assert_eq!(mention_target(Some(1), Some(1), Some(2), false, true), Some(2));
      assert_eq!(mention_target(Some(1), Some(3), Some(2), false, true), None);
      assert_eq!(mention_target(Some(1), None, Some(2), false, true), None);
      assert_eq!(mention_target(None, None, Some(2), false, true), None);
      assert_eq!(mention_target(Some(1), Some(1), None, false, true), None);
   }

   #[test]
   fn honours_the_bot_setting_even_if_a_menu_is_already_open() {
      assert_eq!(mention_target(Some(1), Some(1), Some(2), true, false), None);
      assert_eq!(mention_target(Some(1), Some(1), Some(2), true, true), Some(2));
      assert_eq!(mention_target(Some(1), Some(1), Some(2), false, false), Some(2));
   }
}
