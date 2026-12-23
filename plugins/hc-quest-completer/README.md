# Quest Completer

Automatically accepts and finishes Discord quests (videos, phone videos, PC play quests including V2, console play quests, and Discord Activity quests) and notifies you with an alert sound when each reward is ready to claim.

Ported from TestCord's Questify auto-completer, with its server-list quest button under Home, live progress dialog, quest menu, counted quest types filter, and pause/resume controls.

## Settings

All settings live behind the plugin's cogwheel under **User Settings > Sunbird Settings > Plugins > Quest Completer**:

- **Task types**: Video quests, Phone video quests, Play quests (desktop and desktop V2), Xbox quests, PlayStation quests, Activity quests, and Achievement quests.
- **Automation**: Accept new quests for me, Finish every accepted quest, Run quests side by side, Finish videos quicker (24 s leeway), Pick up after a restart, Pause accepting/finishing, and Claim finished rewards.
- **Button & Notices**: Server list button visibility, badge/pill count indicator, click action, Counted quest types, ignored quest IDs, and banners/sounds/volumes for new, excluded, and completed quests.

## Checks

Run the unit tests from the repository root:

```sh
rustc --edition 2024 --test plugins/hc-quest-completer/src/logic.rs --crate-name hc_quest_completer --out-dir target/logic
target/logic/hc_quest_completer
```

Build the plugin with `cargo hcs build hc-quest-completer`.
