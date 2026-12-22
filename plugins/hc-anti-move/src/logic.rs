#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
   pub id:    u64,
   pub guild: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
   Connected(Channel),
   Disconnected,
   Connecting,
   Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
   Moved,
   Disconnected,
}

impl Change {
   #[must_use]
   pub fn message(self) -> &'static str {
      match self {
         Self::Moved => "Your voice channel changed.",
         Self::Disconnected => "You disconnected from voice.",
      }
   }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertFor {
   Both,
   Moves,
   Disconnects,
}

impl AlertFor {
   #[must_use]
   pub fn from_setting(value: &str) -> Self {
      match value {
         "moves" => Self::Moves,
         "disconnects" => Self::Disconnects,
         _ => Self::Both,
      }
   }

   fn includes(self, change: Change) -> bool {
      matches!(
         (self, change),
         (Self::Both, _) | (Self::Moves, Change::Moved) | (Self::Disconnects, Change::Disconnected)
      )
   }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Watch {
   #[default]
   Idle,
   Armed(Channel),
   Alert(Change),
}

impl Watch {
   #[must_use]
   pub fn arm(self, shown: Channel, checked: Voice) -> Option<Self> {
      if matches!(self, Self::Armed(_)) || checked != Voice::Connected(shown) {
         return None;
      }
      Some(Self::Armed(shown))
   }

   /// The watch ends on the first change, even if that change is filtered out.
   #[must_use]
   pub fn observe(self, voice: Voice, mode: AlertFor) -> Self {
      let Self::Armed(channel) = self else {
         return self;
      };
      let change = match voice {
         Voice::Connected(next) if next.id != channel.id => Change::Moved,
         Voice::Disconnected => Change::Disconnected,
         _ => return self,
      };
      if mode.includes(change) {
         Self::Alert(change)
      } else {
         Self::Idle
      }
   }
}

/// Voice packets may omit the channel field. Only explicit null is a
/// disconnect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelField {
   Id(u64),
   Null,
   Invalid,
}

#[must_use]
pub fn voice_update(watched: Channel, guild: Option<u64>, channel: ChannelField) -> Option<Voice> {
   match channel {
      ChannelField::Id(id) if id != 0 => Some(Voice::Connected(Channel { id, guild })),
      ChannelField::Null if guild == watched.guild => Some(Voice::Disconnected),
      _ => None,
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   const FIRST: Channel = Channel {
      id:    10,
      guild: Some(20),
   };
   const NEXT: Channel = Channel {
      id:    11,
      guild: Some(21),
   };

   #[test]
   fn starts_off_and_stays_off_when_voice_changes() {
      let off = Watch::default();
      assert_eq!(off, Watch::Idle);
      assert_eq!(off.observe(Voice::Connected(FIRST), AlertFor::Both), off);
      assert_eq!(off.observe(Voice::Disconnected, AlertFor::Both), off);
   }

   #[test]
   fn unrelated_or_uncertain_updates_keep_the_watch_armed() {
      let watch = Watch::Armed(FIRST);
      for voice in [
         Voice::Connected(FIRST),
         Voice::Connecting,
         Voice::Unavailable,
      ] {
         assert_eq!(watch.observe(voice, AlertFor::Both), watch);
      }
   }

   #[test]
   fn move_alert_is_kept_until_the_user_acts() {
      let watch = Watch::Armed(FIRST);
      let alert = watch.observe(Voice::Connected(NEXT), AlertFor::Both);
      assert_eq!(alert, Watch::Alert(Change::Moved));
      assert_eq!(alert.observe(Voice::Connected(NEXT), AlertFor::Both), alert);
      assert_eq!(alert.observe(Voice::Disconnected, AlertFor::Both), alert);
   }

   #[test]
   fn disconnect_alert_survives_a_later_join() {
      let watch = Watch::Armed(FIRST);
      let alert = watch.observe(Voice::Disconnected, AlertFor::Both);
      assert_eq!(alert, Watch::Alert(Change::Disconnected));
      assert_eq!(alert.observe(Voice::Connected(NEXT), AlertFor::Both), alert);
   }

   #[test]
   fn only_an_explicit_arm_on_the_same_connected_channel_can_start_a_watch() {
      assert_eq!(
         Watch::Idle.arm(FIRST, Voice::Connected(FIRST)),
         Some(Watch::Armed(FIRST))
      );
      for voice in [
         Voice::Connected(NEXT),
         Voice::Disconnected,
         Voice::Connecting,
         Voice::Unavailable,
      ] {
         assert_eq!(Watch::Idle.arm(FIRST, voice), None);
      }
      assert_eq!(Watch::Armed(FIRST).arm(NEXT, Voice::Connected(NEXT)), None);
   }

   #[test]
   fn rearming_uses_the_new_channel_after_an_alert() {
      let alert = Watch::Alert(Change::Moved);
      let watch = alert.arm(NEXT, Voice::Connected(NEXT)).unwrap();
      assert_eq!(watch.observe(Voice::Connected(NEXT), AlertFor::Both), watch);
      assert_eq!(
         watch.observe(Voice::Disconnected, AlertFor::Both),
         Watch::Alert(Change::Disconnected),
      );
   }

   #[test]
   fn a_filtered_change_silently_ends_the_watch() {
      let watch = Watch::Armed(FIRST);
      for (mode, voice) in [
         (AlertFor::Disconnects, Voice::Connected(NEXT)),
         (AlertFor::Moves, Voice::Disconnected),
      ] {
         let idle = watch.observe(voice, mode);
         assert_eq!(idle, Watch::Idle);
         assert_eq!(idle.observe(Voice::Disconnected, mode), idle);
      }
   }

   #[test]
   fn each_specific_mode_alerts_on_its_selected_change() {
      let watch = Watch::Armed(FIRST);
      assert_eq!(
         watch.observe(Voice::Connected(NEXT), AlertFor::Moves),
         Watch::Alert(Change::Moved),
      );
      assert_eq!(
         watch.observe(Voice::Disconnected, AlertFor::Disconnects),
         Watch::Alert(Change::Disconnected),
      );
   }

   #[test]
   fn settings_have_a_safe_default_for_unknown_values() {
      assert_eq!(AlertFor::from_setting(""), AlertFor::Both);
      assert_eq!(AlertFor::from_setting("both"), AlertFor::Both);
      assert_eq!(AlertFor::from_setting("moves"), AlertFor::Moves);
      assert_eq!(AlertFor::from_setting("disconnects"), AlertFor::Disconnects);
   }

   #[test]
   fn accepts_an_explicit_disconnect_in_the_watched_guild_or_private_call() {
      assert_eq!(
         voice_update(FIRST, FIRST.guild, ChannelField::Null),
         Some(Voice::Disconnected)
      );
      let private = Channel {
         id:    30,
         guild: None,
      };
      assert_eq!(
         voice_update(private, None, ChannelField::Null),
         Some(Voice::Disconnected)
      );
   }

   #[test]
   fn ignores_unrelated_disconnects_and_invalid_channel_fields() {
      assert_eq!(voice_update(FIRST, NEXT.guild, ChannelField::Null), None);
      assert_eq!(voice_update(FIRST, None, ChannelField::Null), None);
      assert_eq!(
         voice_update(FIRST, FIRST.guild, ChannelField::Invalid),
         None
      );
      assert_eq!(voice_update(FIRST, FIRST.guild, ChannelField::Id(0)), None);
   }

   #[test]
   fn accepts_a_move_across_guilds() {
      assert_eq!(
         voice_update(FIRST, NEXT.guild, ChannelField::Id(NEXT.id)),
         Some(Voice::Connected(NEXT)),
      );
   }
}
