# Reveal All Spoilers

Uncovers every spoiler in a message at once, text and images. Ported from Vencord's RevealAllSpoilers.

This plugin is JavaScript, not Rust. HaloCord's script plugins can redraw a message on this device, which the Rust plugin interface cannot do yet.

## Install

Copy `hc-reveal-all-spoilers.js` into HaloCord's plugin folder (`%LOCALAPPDATA%\DiscordPhoenix\sunbird\plugins`) and start Discord.

## Use

Open a message's menu and pick Reveal Spoilers to uncover that message. Reveal Spoilers in Chat is available from any message in the chat and checks its newest 500 cached messages.

On desktop, turn on the double-click shortcut to reveal spoilers by double-clicking a message.

## Settings

| Setting | Default | What it does |
|---|---|---|
| Menu row name | Reveal Spoilers | What the row on the message menu says. |
| Reveal images and files too | on | Also uncovers attachments marked as spoilers. |
| Reveal all spoilers automatically | off | Reveal spoilers as chat messages load, arrive or are edited. Reopen a chat already on screen. |
| Double-click a message to reveal spoilers | off | Reveal that message's spoilers on desktop. |

Nothing is sent to Discord. Reloading the channel brings the spoilers back.

## What differs from Vencord

The original Ctrl-click and Ctrl+Shift-click gestures require a spoiler-specific click event with modifier keys. The HaloCord script host exposes a desktop message double-click without those details. Automatic reveal covers chat messages. Spoilers in profiles and popouts are outside the message hooks.
