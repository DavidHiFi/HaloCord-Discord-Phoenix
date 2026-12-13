# Voice Buttons (hc-voice-buttons)

Part of Equicord's VoiceButtons on Sunbird: quick buttons for the people in your call.

- `/voicebuttons` opens a box listing everyone else in your voice channel or call, with their
  state (speaking, muted, deafened, camera on, streaming). Each row has these buttons:
  **Open DM** opens your DM with them, and **Mute for me** / **Unmute for me** mutes them for you
  only, on this device. Nobody else hears a difference. In a server call, **Server** asks Discord
  whether the server has muted or deafened them, then offers to change either one. That applies to
  everyone and needs the Mute Members or Deafen Members permission.
- Refresh re-reads the call. Names are looked up once and kept while Discord is open.
- Nothing happens until you press a button. At most 50 people are listed.

## What is missing

The buttons on the voice panel itself (Sunbird has no spot on the voice rows) and the original's
settings.

## Settings

None. Ships off.

## Sunbird builds and what is proven

Builds against the current pin. Uses the voice engine's local mute and the same DM route as Direct
Message Opener. Server mute reads `/guilds/{server}/voice-states/{person}` and changes the member,
as Clear My Server Mute does. Not yet tried in a real call.

## Tests

`rustc --edition 2024 --test plugins/hc-voice-buttons/src/logic.rs --crate-name hc_voice_buttons --out-dir target/logic && target/logic/hc_voice_buttons`
