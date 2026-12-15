//! What to draw beside someone who left the server. No host calls, so it tests on the host.

/// Whether the cache says a message's author is still in its server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
   /// Still a member, or there is no server (DMs, webhooks).
   Stays,
   /// Not in the server's member list.
   Left,
   /// Not read yet.
   Unknown,
}

/// The red cross the original draws after the name of someone who left.
#[must_use]
pub fn mark(standing: Standing) -> Option<String> {
   (standing == Standing::Left).then(|| "✕".to_owned())
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn marks() {
      assert_eq!(mark(Standing::Stays), None);
      assert_eq!(mark(Standing::Unknown), None);
      assert_eq!(mark(Standing::Left).unwrap(), "✕");
   }
}
