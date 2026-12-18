# Voice Buttons (hc-voice-buttons)

Equicord's VoiceButtons on Sunbird: quick buttons for the people in your call.

- Every person under a voice channel has up to three icons at the end of their row:
  - **Chat** opens your DM with them. On your own row it opens your newest DM, with the DM
    list beside it.
  - **Mute** mutes them for you only, on this device. On your own row it is your own mute.
  - **Deafen** mutes them and, with that setting on, hides their camera, for you only. On
    your own row it is your own deafen.
- The mute and deafen icons turn red with a line through them while they are on.
- Your own row shows what everyone else sees, as the server lists you, so fake mute and fake
  deafen from HaloCord Fake Voice or the Stream Deck stay red on it, through a stream starting
  or stopping too.
- With **Use server mute and deafen** on, mute and deafen change it for everyone where you
  have the permission, and work on this device where you don't. Your own row only does that
  with **Use server mute and deafen on yourself** on as well.
- `/voicebuttons` lists your call in a box with the same buttons as words, plus **Server**,
  which asks Discord how the server has someone muted and offers to change it. At most 50
  people are listed.
- Right-clicking a person you share a call with also offers **Open DM**, **Mute for me…**
  and, with the server setting on, **Server mute or deafen…**.
- Nothing happens until you press a button. Ships off.

## Settings

| Setting | Default (Equicord's) |
|---|---|
| Chat button | on |
| Mute button | on |
| Deafen button | on |
| Deafen hides their camera | on |
| Use server mute and deafen | off |
| Use server mute and deafen on yourself | off |
| Buttons on your own row | Display |
| Which name to show | Both |
| Button side | Left |

## What differs from the original

- **Mute their soundboard** is not here: Sunbird's voice calls have no way to mute one
  person's soundboard sounds on this device (`voice` has `set-local-mute` and
  `set-local-video-off` only).
- The icons always end the row, so **Button side** only moves the buttons in
  `/voicebuttons`. Icons have no hover tip, so **Which name to show** applies there too.

## Sunbird builds

The icons need a Sunbird with the `voice-user` decoration and `decorator.take-presses`.

## Tests

`rustc --edition 2024 --test plugins/hc-voice-buttons/src/logic.rs --crate-name hc_voice_buttons --out-dir target/logic && target/logic/hc_voice_buttons`
