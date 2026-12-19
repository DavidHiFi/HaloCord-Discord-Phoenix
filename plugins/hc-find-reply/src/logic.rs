use std::collections::BTreeMap;

pub struct Candidate {
   pub id: u64,
   pub author: Option<u64>,
   pub reply_to: Option<u64>,
   pub referenced_author: Option<u64>,
   pub content: String,
}

#[must_use]
pub fn replies(
   messages: &[Candidate],
   target: u64,
   author: Option<u64>,
   include_pings: bool,
   include_author: bool,
) -> Vec<&Candidate> {
   let authors: BTreeMap<_, _> = messages
      .iter()
      .filter_map(|m| Some((m.id, m.author?)))
      .collect();
   let mentions = author
      .filter(|_| include_pings)
      .map(|id| [format!("<@{id}>"), format!("<@!{id}>")]);
   let mut matches: Vec<_> = messages
      .iter()
      .filter(|message| {
         message.id > target
            && (message.reply_to == Some(target)
               || mentions
                  .as_ref()
                  .is_some_and(|tokens| tokens.iter().any(|token| message.content.contains(token)))
               || (include_author
                  && author.is_some()
                  && message.reply_to.is_some_and(|id| {
                     message
                        .referenced_author
                        .or_else(|| authors.get(&id).copied())
                        == author
                  })))
      })
      .collect();
   matches.sort_unstable_by_key(|message| message.id);
   matches.dedup_by_key(|message| message.id);
   matches
}

#[cfg(test)]
mod tests {
   use super::*;

   fn message(id: u64, author: u64, reply_to: Option<u64>, content: &str) -> Candidate {
      Candidate {
         id,
         author: Some(author),
         reply_to,
         referenced_author: None,
         content: content.into(),
      }
   }

   #[test]
   fn picks_only_later_direct_replies_in_order_by_default() {
      let messages = [
         message(30, 5, Some(10), ""),
         message(19, 5, None, "<@3>"),
         message(18, 5, Some(10), ""),
         message(9, 5, Some(10), ""),
         message(18, 5, Some(10), ""),
      ];
      let ids: Vec<_> = replies(&messages, 10, Some(3), false, false)
         .into_iter()
         .map(|m| m.id)
         .collect();
      assert_eq!(ids, [18, 30]);
   }

   #[test]
   fn covers_optional_mentions_and_other_replies_by_author() {
      let messages = [
         message(13, 4, None, "<@30>"),
         message(14, 4, None, "<@!3>"),
         message(15, 3, None, ""),
         message(16, 9, Some(15), ""),
         Candidate {
            referenced_author: Some(3),
            ..message(19, 8, Some(2), "")
         },
      ];
      assert_eq!(replies(&messages, 10, Some(3), true, false)[0].id, 14);
      let ids: Vec<_> = replies(&messages, 10, Some(3), false, true)
         .into_iter()
         .map(|m| m.id)
         .collect();
      assert_eq!(ids, [16, 19]);
      assert!(replies(&messages, 10, None, true, true).is_empty());
   }
}
