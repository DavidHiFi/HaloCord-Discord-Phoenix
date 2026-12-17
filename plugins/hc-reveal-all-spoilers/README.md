# Reveal All Spoilers

Uncovers every spoiler in a message at once, text and images. Ported from Vencord's RevealAllSpoilers.

This plugin is JavaScript, not Rust. Sunbird's script plugins can redraw a message on this device, which the Rust plugin interface cannot do yet.

## Install

Copy `hc-reveal-all-spoilers.js` into Sunbird's plugin folder (`%LOCALAPPDATA%\DiscordPhoenix\sunbird\plugins`) and start Discord.

## Use

Open a message's menu and pick Reveal Spoilers, or Reveal Spoilers in Chat to uncover the chat's newest 500 messages. The rows only show on messages that have a spoiler.

## Settings

| Setting | Default | What it does |
|---|---|---|
| Menu row name | Reveal Spoilers | What the row on the message menu says. |
| Reveal images and files too | on | Also uncovers attachments marked as spoilers. |
| Reveal all spoilers automatically | off | No spoilers at all when enabled. A chat already on screen changes once it is reopened. |

Nothing is sent to Discord. Reloading the channel brings the spoilers back.

## What differs from Vencord

Vencord revealed a message's spoilers on Ctrl-click, and the whole chat's on Ctrl+Shift-click. Phoenix gives plugins no click on a spoiler, so both are menu rows.
