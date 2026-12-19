#[must_use]
pub fn user_id(text: &str) -> Option<u64> {
   let text = text.trim();
   let value = text
      .strip_prefix("<@")
      .and_then(|mention| mention.strip_suffix('>'))
      .map_or(text, |id| id.strip_prefix('!').unwrap_or(id));
   if !(17..=20).contains(&value.len()) || !value.bytes().all(|byte| byte.is_ascii_digit()) {
      return None;
   }
   value.parse().ok().filter(|id| *id > 0)
}

#[must_use]
pub fn recipient_body(id: u64) -> String {
   format!(r#"{{"recipient_id":"{id}"}}"#)
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn accepts_ids_and_mentions() {
      let id = 123_456_789_012_345_678;
      assert_eq!(user_id(" 123456789012345678 "), Some(id));
      assert_eq!(user_id("<@123456789012345678>"), Some(id));
      assert_eq!(user_id("<@!123456789012345678>"), Some(id));
   }

   #[test]
   fn rejects_zero_overflow_and_invalid_inputs() {
      for text in [
         "",
         "42",
         "+123456789012345678",
         "<@&123456789012345678>",
         "<@123456789012345678",
         "000000000000000000",
         "18446744073709551616",
      ] {
         assert_eq!(user_id(text), None, "{text}");
      }
   }

   #[test]
   fn creates_a_single_recipient_payload() {
      assert_eq!(
         recipient_body(123_456_789_012_345_678),
         r#"{"recipient_id":"123456789012345678"}"#
      );
   }
}
