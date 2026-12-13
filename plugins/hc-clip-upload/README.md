# Clip Upload (hc-clip-upload)

Equicord's ClipUpload on Sunbird: a video file you pick goes to the chat as a Discord clip.

- `/clipupload` asks for an MP4, asks "Send run.mp4 (4.2 MB) here as a clip called "run"?" and
  sends it to the open chat as you, marked as a clip with its title, the time and the people in it.
- `title:` sets the title (left out: the file's name), `text:` adds a message, `with:` lists
  someone else in the clip, `spoiler:` hides it behind a spoiler.
- Only MP4 (H.264 video, AAC sound) works, as in Equicord. Equicord could convert other videos
  with ffmpeg in the browser; a plugin here has no ffmpeg, so convert the video first.
- If Discord says the file is too big for your account, Big File Upload (`/bigupload`) can put it
  on a file host instead. It goes there as a link, not a clip, so that part is not repeated here.
- If you leave the chat (or switch account) while it uploads, nothing is sent and the upload is
  thrown away.

## What is not ported

- The button in the message box's plus menu: Sunbird has no way for a plugin to add one there
  (fork change H), so it is a command.
- Reading the game and the people from a clip Discord recorded, and stamping that into the file:
  Equicord read it with Electron's native side. Here you give the title and one other person.
- Sunbird reads a command's file up to 25 MB.

## Settings

| Setting | Default |
|---|---|
| Ask before sending | on |
| Put me in the clip | on |

Ships off, since it sends messages as you.

## Sunbird builds and what is proven

Builds against fork `df168463`. The upload follows Equicord's: reserve an
upload with the clip fields, put the bytes, then send the message with the same fields. Not yet
tried with a real send.

## Tests

`rustc --edition 2024 --test plugins/hc-clip-upload/src/logic.rs --crate-name hc_clip_upload --out-dir target/logic && target/logic/hc_clip_upload`
