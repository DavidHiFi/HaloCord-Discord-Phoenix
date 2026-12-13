# Big file upload (hc-halo-big-upload)

HaloCord Yapfast's Big file upload on Sunbird, with the settings of TestCord's
BigFileUploadEnhanced that Sunbird can do: a file too big for Discord goes to Catbox or Litterbox
instead, and its link lands in your message box for you to send, or is sent right away.

- `/bigupload` asks for a file, asks "Upload <file> (<size>) to Catbox?" (a setting), uploads it,
  and types the link into the message box (or copies it). Nothing is sent to Discord: you send the
  link yourself. If the chat on screen is no longer the one you ran it in, the link is copied
  instead, so it never lands in another chat's draft.
- With "Send the link right away" on, the link goes out as a message of its own in the chat you
  ran `/bigupload` in. If Discord refuses it, the link goes to the message box or is copied.
- "Wrap video links" puts `https://embeds.video/` in front of a video's link, a third-party site
  that plays it in chat.
- Catbox keeps files for good (up to 200 MB). Litterbox keeps them for 1, 12, 24 or 72 hours (up to
  1 GB). Anyone with the link can download the file.

## Limits on Sunbird

- Sunbird reads a command's file only up to 25 MB, and waits 15 s for a web request, so today this
  covers files between Discord's limit and 25 MB on a fast enough connection.
- Yapfast caught a too-big file as you dropped or picked it in the message box. Sunbird has no hook
  there: it needs one that hands a plugin the files staged in the message box (their path or
  bytes) before Phoenix checks their size, and lets it take a file out. With it, and a streamed
  upload from a path, this could work as Yapfast's did.
- BigFileUploadEnhanced added an Upload row to the message box's attach menu and drew Catbox
  pictures under messages Discord did not embed. Sunbird has neither an attach menu slot nor a
  way to draw a picture under a message, so both are left out. Its GoFile, FileFast and custom
  ShareX hosts are left out too (its own code marks GoFile and FileFast as broken).

## Settings

| Setting | Default |
|---|---|
| File host | Catbox |
| Litterbox keeps files for | 72 hours |
| Ask before uploading | on |
| Put the link in the message box | on (off copies it) |
| Send the link right away | off |
| Show where the file goes | on |
| Wrap video links so they play in chat | off |

Ships off.

## Sunbird builds and what is proven

Works on stock Sunbird. Version 0.2.0 (sending the link, where it goes, video links) is not yet
tried on a real install. Loads on Sunbird 0.8.1 with Discord Phoenix 2.0.100825
on Linux with no plugin errors; ships off. Not yet tried with a real upload. Files are capped at 25
MB, the most Sunbird hands a command's file option.

## Tests

`rustc --edition 2024 --test plugins/hc-halo-big-upload/src/logic.rs --crate-name hc_halo_big_upload --out-dir target/logic && target/logic/hc_halo_big_upload`
