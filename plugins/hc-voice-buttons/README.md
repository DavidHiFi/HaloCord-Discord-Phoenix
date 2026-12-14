# Voice Buttons (hc-voice-buttons)

Equicord's VoiceButtons on Sunbird: quick buttons for the people in your call.

- `/voicebuttons` opens a box listing everyone in your voice channel or call, with their
  state (speaking, muted, deafened, camera on, streaming). Each row has buttons, controlled
  by the settings below:
  - **Open DM** opens your DM with them.
  - **Mute me / Mute for me** mutes them for you only, on this device (or you, on your own
    row). Nobody else hears a difference.
  - **Deafen for me** also hides their camera for you on this device, when that setting is on.
  - **Server** asks Discord whether the server has muted or deafened them, then offers to
    change either one. That applies to everyone and needs the Mute Members or Deafen Members
    permission.
- Right-clicking a person you share a call with also offers **Open DM**, **Mute for me…**
  and, when the server setting below is on, **Server mute or deafen…**. These show only while
  you are in a voice channel or call together.
- With **Use server mute and deafen** on, the mute and deafen buttons do the server change
  instead of the on-this-device one, in server calls. With **Also server mute or deafen
  yourself** on, doing that to someone else does the same to you, and your own row's buttons
  use the server change too.
- Refresh re-reads the call. Names are looked up once and kept while Discord is open.
- Nothing happens until you press a button. At most 50 people are listed. Ships off.

## Settings

| Setting | Default (Equicord's) |
|---|---|
| Chat button | on |
| Mute button | on |
| Deafen button | on |
| Deafen hides their camera | on |
| Use server mute and deafen | off |
| Also server mute or deafen yourself | off |
| Buttons on your own row | Display |
| Which name to show | Both |
| Button side | Left |

The original's **Mute their soundboard** setting is not here: Sunbird's voice calls give a
plugin no way to mute one person's soundboard sounds on this device. That needs a fork hook
(`voice-member`, below). Your own row has no Open DM button either: the original sends you
to your DM list, and Sunbird cannot open that list for you; use Discord's DM button.

## What is missing

The buttons on the voice panel itself, on each person's row in the voice list. Sunbird has
no pressable spot there: its decorations on those rows draw text and icons only. The fork
hook needed is `voice-member`: pressable buttons drawn on each voice member row, modelled on
the user panel code (`user_panel.rs`), with presses reaching the plugin by user and button.
Claimed by s40-p04 as a spec (see `D:\Agent Work\sunbird-swarm\swarm40\s40-p04.md`); not
built this round because the tower was under its disk floor for fork builds.

## Sunbird builds and what is proven

Builds against the current pin. Uses the voice engine's local mute, camera hide, self
mute/deafen and the same DM route as Direct Message Opener. Server mute reads
`/guilds/{server}/voice-states/{person}` and changes the member, as Clear My Server Mute
does. The menu rows use the same routes. Not yet tried in a real call.

## Tests

`rustc --edition 2024 --test plugins/hc-voice-buttons/src/logic.rs --crate-name hc_voice_buttons --out-dir target/logic && target/logic/hc_voice_buttons`
