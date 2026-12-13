//! The permission names, and what a member can do in a channel.
//!
//! [`effective`] follows Discord's own order: a member's roles' permissions,
//! then @everyone's channel overwrite, then every role's, then the member's
//! own. It mirrors the one in `hc-halo-hidden-things`, which only asks
//! whether a channel can be seen.

/// The permissions the card lists, in Discord's own order.
pub const PERMISSIONS: [(u64, &str); 47] = [
   (1 << 0, "Create Invite"),
   (1 << 1, "Kick Members"),
   (1 << 2, "Ban Members"),
   (1 << 3, "Administrator"),
   (1 << 4, "Manage Channels"),
   (1 << 5, "Manage Server"),
   (1 << 6, "Add Reactions"),
   (1 << 7, "View Audit Log"),
   (1 << 8, "Priority Speaker"),
   (1 << 9, "Video"),
   (1 << 10, "View Channel"),
   (1 << 11, "Send Messages"),
   (1 << 12, "Manage Messages"),
   (1 << 13, "Embed Links"),
   (1 << 14, "Attach Files"),
   (1 << 15, "Read History"),
   (1 << 16, "Mention Everyone"),
   (1 << 17, "External Emojis"),
   (1 << 18, "View Insights"),
   (1 << 19, "Connect"),
   (1 << 20, "Speak"),
   (1 << 21, "Mute Members"),
   (1 << 22, "Deafen Members"),
   (1 << 23, "Move Members"),
   (1 << 24, "Voice Activity"),
   (1 << 25, "Change Nickname"),
   (1 << 26, "Manage Nicknames"),
   (1 << 27, "Manage Roles"),
   (1 << 28, "Manage Webhooks"),
   (1 << 29, "Manage Expressions"),
   (1 << 30, "Use Commands"),
   (1 << 31, "Request to Speak"),
   (1 << 32, "Manage Events"),
   (1 << 33, "Manage Threads"),
   (1 << 34, "Public Threads"),
   (1 << 35, "Private Threads"),
   (1 << 36, "External Stickers"),
   (1 << 37, "Send in Threads"),
   (1 << 38, "Activities"),
   (1 << 39, "Timeout Members"),
   (1 << 40, "Creator Analytics"),
   (1 << 41, "Soundboard"),
   (1 << 42, "Create Expressions"),
   (1 << 43, "Create Events"),
   (1 << 44, "External Sounds"),
   (1 << 45, "Voice Messages"),
   (1 << 46, "Send Polls"),
];

/// Administrator, which grants every other permission.
pub const ADMINISTRATOR: u64 = 1 << 3;
/// View Channel, which a channel's overwrites most often take away.
#[cfg(test)]
pub const VIEW_CHANNEL: u64 = 1 << 10;

/// One channel overwrite: who it is for, and what it allows and denies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overwrite {
   pub id:    u64,
   /// 0 for a role, 1 for a member.
   pub kind:  u8,
   pub allow: u64,
   pub deny:  u64,
}

/// What `me` may do in a channel with `overwrites`, on server `guild` owned by
/// `owner`, holding `my_roles`.
#[must_use]
pub fn effective(
   me: u64,
   guild: u64,
   owner: Option<u64>,
   my_roles: &[u64],
   everyone_perm: u64,
   role_perm: &[(u64, u64)],
   overwrites: &[Overwrite],
) -> u64 {
   if owner == Some(me) {
      return u64::MAX;
   }
   let mut allowed = my_roles
      .iter()
      .filter_map(|id| role_perm.iter().find(|(role, _)| role == id))
      .fold(everyone_perm, |all, &(_, perm)| all | perm);
   if allowed & ADMINISTRATOR != 0 {
      return u64::MAX;
   }
   if let Some(base) = overwrites
      .iter()
      .find(|over| over.kind == 0 && over.id == guild)
   {
      allowed = (allowed & !base.deny) | base.allow;
   }
   let (allow, deny) = overwrites
      .iter()
      .filter(|over| over.kind == 0 && over.id != guild && my_roles.contains(&over.id))
      .fold((0, 0), |(allow, deny), over| {
         (allow | over.allow, deny | over.deny)
      });
   allowed = (allowed & !deny) | allow;
   if let Some(own) = overwrites.iter().find(|over| over.kind == 1 && over.id == me) {
      allowed = (allowed & !own.deny) | own.allow;
   }
   allowed
}

/// What `me` may do in a DM, which has no roles: a fixed base, then @everyone's
/// overwrite, then the member's own.
#[must_use]
pub fn dm(me: u64, overwrites: &[Overwrite]) -> u64 {
   /// What a DM allows before any overwrite: the everyday message and call bits.
   const BASE: u64 = (1 << 0)      // Create Invite
      | (1 << 6)                  // Add Reactions
      | (1 << 10)                 // View Channel
      | (1 << 11)                 // Send Messages
      | (1 << 13)                 // Embed Links
      | (1 << 14)                 // Attach Files
      | (1 << 15)                 // Read History
      | (1 << 17)                 // External Emojis
      | (1 << 19)                 // Connect
      | (1 << 20)                 // Speak
      | (1 << 36)                 // External Stickers
      | (1 << 45); // Voice Messages
   let mut allowed = BASE;
   if let Some(base) = overwrites.iter().find(|over| over.kind == 0) {
      allowed = (allowed & !base.deny) | base.allow;
   }
   if let Some(own) = overwrites.iter().find(|over| over.kind == 1 && over.id == me) {
      allowed = (allowed & !own.deny) | own.allow;
   }
   allowed
}

/// Whether `name` names the permissions settings page.
#[must_use]
pub fn is_permissions_page(name: &str) -> bool {
   name.to_lowercase().contains("permission")
}

/// The permission rows for `allowed`: each known permission's name and
/// whether it is allowed, denied ones only when `denied`, at most `most`.
#[must_use]
pub fn rows(allowed: u64, denied: bool, most: usize) -> Vec<(&'static str, bool)> {
   PERMISSIONS
      .iter()
      .filter_map(|&(bit, name)| {
         let on = allowed & bit != 0;
         (on || denied).then_some((name, on))
      })
      .take(most)
      .collect()
}

/// A decimal bitfield, as Discord stores permissions, or 0.
#[cfg(test)]
#[must_use]
pub fn bits(text: &str) -> u64 {
   text.trim().parse().unwrap_or(0)
}

#[cfg(test)]
mod tests {
   use super::{
      ADMINISTRATOR,
      Overwrite,
      VIEW_CHANNEL,
      bits,
      dm,
      effective,
      is_permissions_page,
      rows,
   };

   const GUILD: u64 = 10;
   const ME: u64 = 99;

   fn over(id: u64, kind: u8, allow: u64, deny: u64) -> Overwrite {
      Overwrite { id, kind, allow, deny }
   }

   #[test]
   fn no_overwrites_keeps_the_roles_permissions() {
      let roles = [(1, VIEW_CHANNEL)];
      assert_eq!(
         effective(ME, GUILD, None, &[1], 0, &roles, &[]),
         VIEW_CHANNEL
      );
      assert_eq!(effective(ME, GUILD, None, &[], 0, &[], &[]), 0);
   }

   #[test]
   fn the_owner_and_administrators_get_everything() {
      assert_eq!(effective(ME, GUILD, Some(ME), &[], 0, &[], &[]), u64::MAX);
      assert_eq!(
         effective(ME, GUILD, None, &[1], 0, &[(1, ADMINISTRATOR)], &[]),
         u64::MAX
      );
   }

   #[test]
   fn everyone_comes_before_roles_and_the_member_last() {
      let everyone = over(GUILD, 0, 0, VIEW_CHANNEL);
      let role = over(1, 0, VIEW_CHANNEL, 0);
      let member = over(ME, 1, 0, VIEW_CHANNEL);
      assert_eq!(
         effective(ME, GUILD, None, &[1], VIEW_CHANNEL, &[(1, 0)], &[everyone, role]),
         VIEW_CHANNEL,
         "a role allow beats @everyone's deny"
      );
      assert_eq!(
         effective(
            ME,
            GUILD,
            None,
            &[1],
            VIEW_CHANNEL,
            &[(1, 0)],
            &[everyone, role, member]
         ),
         0,
         "the member's own deny wins"
      );
   }

   #[test]
   fn rows_list_what_is_allowed_and_can_include_denied() {
      let allowed = VIEW_CHANNEL | ADMINISTRATOR;
      assert_eq!(rows(allowed, false, 10), vec![("Administrator", true), ("View Channel", true)]);
      assert_eq!(rows(allowed, true, 2), vec![("Create Invite", false), ("Kick Members", false)]);
      assert!(rows(0, false, 10).is_empty());
   }

   #[test]
   fn a_dm_allows_the_everyday_bits_until_an_overwrite_takes_them() {
      assert_ne!(dm(ME, &[]), 0);
      let closed = over(ME, 1, 0, VIEW_CHANNEL | (1 << 11));
      assert_eq!(dm(ME, &[closed]) & VIEW_CHANNEL, 0);
      let reopened = over(ME, 1, VIEW_CHANNEL, 0);
      assert_ne!(dm(ME, &[reopened]) & VIEW_CHANNEL, 0);
   }

   #[test]
   fn names_and_bitfields() {
      assert!(is_permissions_page("Permissions"));
      assert!(is_permissions_page("channel permissions"));
      assert!(!is_permissions_page("Appearance"));
      assert_eq!(bits("1024"), 1024);
      assert_eq!(bits(""), 0);
      assert_eq!(bits("no"), 0);
   }
}
