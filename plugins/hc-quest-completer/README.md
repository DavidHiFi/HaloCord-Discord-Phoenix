# Quest Completer

Open **Quests** under Home, or choose **Open quest dashboard** in the plugin settings. The dashboard lists four quests per page. It puts rewards ready to claim first, then accepted quests and invitations. Each group shows the nearest deadline first. Times use the local time zone, with UTC marked when the local offset is unavailable.

**Open Discord Quests** takes you to Discord to accept a quest, perform the required activity or claim the reward. The plugin reads the progress Discord reports. An empty progress field means Discord has yet to report a value. No action in the dashboard generates play time, streams or achievements.

## Controls

- **Counted types** selects which tasks and rewards affect the badge and notifications. The dashboard still shows the rest.
- **Ignore** removes one quest from the count. Turn on **Show ignored quests** to find it and choose **Show again**. **Reset ignored** clears this account's list.
- The server list button can show a count, a highlight, both or neither. Choose when it appears and what it opens.
- Set the refresh interval to zero to use manual refresh. Discord's rate limit still applies. Expiry dates update locally between refreshes.

## Checks

The standalone Rust tests cover deadlines, account switches, stale row actions, pagination, progress and rate limits. Run them from the repository root with `rustc --edition 2024 --test plugins/hc-quest-completer/src/logic.rs -o target/quest-tests` followed by `target/quest-tests`. Build the plugin with `cargo hcs build hc-quest-completer`.
