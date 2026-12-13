# Moyai

Boom. Plays the moyai sound when a moyai emoji is sent, reacted with, or
used as a voice effect. Ported from Equicord's Moyai by Megu and Nuckyz.

Notes on the port:

- Sunbird plays WAV sounds, so both quality choices load the WAV boom from
  Equibored (the original's Normal choice loads an MP3, which no plugin can
  decode here). Rapid booms from one message space out by 300 ms and each
  new boom cuts the last one off, where the original overlaps them.
- There is no window-focus read for plugins, so the "Even when unfocused"
  setting is kept but the boom plays either way, which is also the
  original's default.
- For reactions, the reacting person's bot check reads their profile once
  and keeps it.

Ships switched off.
