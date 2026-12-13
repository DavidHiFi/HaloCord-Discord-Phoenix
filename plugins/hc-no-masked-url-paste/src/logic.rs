//! When a paste is a bare link, with no Sunbird calls, so it tests on the host.

/// `pasted` as the link to paste in place of a masked one, or `None` when it is
/// not one link. With `trim`, spaces and line breaks around it go.
#[must_use]
pub fn link(pasted: &str, trim: bool) -> Option<&str> {
   let link = if trim { pasted.trim() } else { pasted };
   let rest = link
      .strip_prefix("https://")
      .or_else(|| link.strip_prefix("http://"))?;
   (!rest.is_empty() && !link.contains(char::is_whitespace)).then_some(link)
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn bare_links_pass() {
      assert_eq!(link("https://a.b/c?d=e", true), Some("https://a.b/c?d=e"));
      assert_eq!(link("http://x.y", true), Some("http://x.y"));
      assert_eq!(link("  https://a.b\n", true), Some("https://a.b"));
   }

   #[test]
   fn other_text_does_not() {
      assert_eq!(link("see https://a.b", true), None);
      assert_eq!(link("https://", true), None);
      assert_eq!(link("ftp://a.b", true), None);
      assert_eq!(link("plain words", true), None);
      assert_eq!(link(" https://a.b", false), None);
   }
}
