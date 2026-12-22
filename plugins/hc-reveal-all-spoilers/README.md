# Reveal All Spoilers

Uncovers every spoiler in a message at once, text and images. Ported from Vencord's RevealAllSpoilers.

This plugin is JavaScript, not Rust. Sunbird's script plugins can redraw a message on this device, which the Rust plugin interface cannot do yet.

## Install

Copy `hc-reveal-all-spoilers.js` into Sunbird's plugin folder (`%LOCALAPPDATA%\DiscordPhoenix\sunbird\plugins`) and start Discord.

## Use

Open a message's menu and pick Reveal Spoilers. The row only shows on messages that have a spoiler.

## Settings

| Setting | Default | What it does |
|---|---|---|
| Auto reveal | off | Shows every message that arrives with no spoilers at all, text and attachments. |

Nothing is sent to Discord. Reloading the channel brings the spoilers back.

## What differs from Vencord

Vencord revealed a message's spoilers on Ctrl-click, and the whole chat's on Ctrl+Shift-click. Phoenix gives plugins no click on a spoiler, so the reveal is a menu row, plus the switch for new messages.
