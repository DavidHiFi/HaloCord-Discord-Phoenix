# Voice Messages (hc-voice-messages)

Part of Vencord's VoiceMessages on Sunbird: send a sound file as a real Discord voice message,
the kind with a waveform and a length, without a phone.

- `/voicemessage sound:<file>` picks a WAV, Ogg or MP3 file, asks "Send hello.wav (0:12, 1.1 MB)
  here as a voice message?" and sends it to the open chat as you. The file itself is sent as it is.
- The waveform has about ten points a second (at most 256), with the loudest point at full height.
- A WAV (PCM of 8, 16, 24 or 32 bits, or float) has its length and waveform worked out from its
  samples.
- An Ogg (Opus or Vorbis) or MP3 has its length counted from its packets. Its waveform is a rough
  one, since the sound is not decoded: an Ogg's follows how big each packet is, an MP3's the volume
  each frame states. An Ogg made at a constant bit rate shows a flat waveform.
- Any other file is refused with a plain message.
- Discord takes no text on a voice message, so there is none.
- Cancelling the question sends nothing. If you leave the chat (or switch account) before it
  sends, nothing is sent.

## What is missing

Recording from the microphone, and the "Send Voice Message" entry on the upload button's menu.
Neither can be done without a hook into the message box, which Sunbird doesn't have.

## Settings

| Setting | Default |
|---|---|
| Ask before sending | on |

Ships off, since it sends messages as you.

## Sunbird builds and what is proven

Builds against the current pin. The send goes through `send-multipart`, with the voice message
flag (8192) and the attachment's `duration_secs` and `waveform` in the message JSON, the way the
Discord API documents them. Not yet tried with a real send, so whether Discord plays a WAV or MP3
as a voice message (its own apps record Ogg) is not confirmed.

The lengths were checked against ffprobe on eight Ogg and MP3 files made from one spoken WAV: all
within 0.03 seconds.

## Tests

`rustc --edition 2024 --test plugins/hc-voice-messages/src/logic.rs --crate-name hc_voice_messages --out-dir target/logic && target/logic/hc_voice_messages`
