//! Finding the first reply to a message in pages of later messages.

use std::collections::HashMap;

/// A later message, as much of it as the search needs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Later {
   pub id:       u64,
   pub author:   u64,
   /// The message it replies to.
   pub replies:  Option<u64>,
   pub mentions: Vec<u64>,
}

/// What counts as a reply.
#[derive(Clone, Copy, Default)]
pub struct Rules {
   /// Messages that mention the author count too.
   pub pings:  bool,
   /// Messages that reply to any message by the author count too.
   pub author: bool,
}

/// The replies to message `target` by `author` among `later`, oldest first. `known` maps
/// message ids to their authors, so a reply to any of the author's messages can count.
#[must_use]
pub fn replies(
   later: &[Later],
   target: u64,
   author: u64,
   rules: Rules,
   known: &HashMap<u64, u64>,
) -> Vec<u64> {
   let mut sorted: Vec<&Later> = later.iter().filter(|each| each.id > target).collect();
   sorted.sort_by_key(|each| each.id);
   sorted
      .into_iter()
      .filter(|each| {
         each.replies == Some(target)
            || (rules.pings && each.mentions.contains(&author))
            || (rules.author
               && each.replies.is_some_and(|replied| known.get(&replied) == Some(&author)))
      })
      .map(|each| each.id)
      .collect()
}

/// The API path for up to 100 messages after `after`.
#[must_use]
pub fn page_path(channel: u64, after: u64) -> String {
   format!("/channels/{channel}/messages?after={after}&limit=100")
}

/// The id the next page starts after: the newest seen.
#[must_use]
pub fn next_after(page: &[Later]) -> Option<u64> {
   page.iter().map(|each| each.id).max()
}

#[cfg(test)]
mod tests {
   use super::*;

   fn later(id: u64, author: u64, replies: Option<u64>, mentions: &[u64]) -> Later {
      Later { id, author, replies, mentions: mentions.to_vec() }
   }

   #[test]
   fn finds_the_oldest_reply() {
      let page = [later(30, 2, Some(10), &[]), later(20, 3, Some(10), &[]), later(15, 4, None, &[])];
      assert_eq!(replies(&page, 10, 1, Rules::default(), &HashMap::new()), [20, 30]);
   }

   #[test]
   fn counts_the_authors_own_reply_to_the_message() {
      let page = [later(20, 1, Some(10), &[]), later(30, 2, Some(10), &[])];
      assert_eq!(replies(&page, 10, 1, Rules::default(), &HashMap::new()), [20, 30]);
   }

   #[test]
   fn author_rule_counts_replies_to_any_of_the_authors_messages() {
      let known: HashMap<u64, u64> = [(5, 1), (6, 2)].into_iter().collect();
      let page = [later(15, 1, Some(5), &[]), later(20, 3, Some(5), &[]), later(30, 4, Some(6), &[])];
      let on = Rules { pings: false, author: true };
      assert!(replies(&page, 10, 1, Rules::default(), &known).is_empty());
      assert_eq!(replies(&page, 10, 1, on, &known), [15, 20]);
      let only_other = [later(30, 4, Some(6), &[])];
      assert!(replies(&only_other, 10, 1, on, &known).is_empty());
   }

   #[test]
   fn pings_count_when_asked() {
      let page = [later(20, 2, None, &[1]), later(30, 3, Some(10), &[])];
      assert_eq!(replies(&page, 10, 1, Rules::default(), &HashMap::new()), [30]);
      assert_eq!(replies(&page, 10, 1, Rules { pings: true, author: false }, &HashMap::new()), [20, 30]);
   }

   #[test]
   fn nothing_found() {
      let other = [later(20, 2, Some(5), &[])];
      assert!(replies(&other, 10, 1, Rules::default(), &HashMap::new()).is_empty());
   }

   #[test]
   fn paging() {
      assert_eq!(page_path(7, 10), "/channels/7/messages?after=10&limit=100");
      assert_eq!(next_after(&[later(20, 1, None, &[]), later(40, 1, None, &[])]), Some(40));
      assert_eq!(next_after(&[]), None);
   }
}
