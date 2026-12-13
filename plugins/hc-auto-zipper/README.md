# Auto Zipper (hc-auto-zipper)

Equicord's AutoZipper on Sunbird: files get packed into one zip and sent to the chat.

- `/zip 3` (any number from 1 to 10) asks for that many files one after another, packs them into
  one zip, asks "Send files.zip (3 files, 1.2 MB) here?" and sends it to the open chat as you.
  `name:` names the zip (left out: the only file's name, or `files`), `text:` adds a message.
- `/zip auto` takes one file and sends it as it is, unless its ending is on the Kinds to zip list
  or it is over your upload limit: then it goes out as a zip.
- `/zip pick` takes several files from one picker. Sunbird's several-files picker only works on
  Linux desktop for now; on Windows and macOS it picks nothing and says to use `/zip 3` and so on.
- Two files with the same name keep both: the second becomes `name (2).txt`.
- Pictures, videos and files that are already zips are stored as they are; the rest are shrunk
  (deflate) unless Shrink files is off. A zip over your upload limit is not sent; Big File Upload
  (`/bigupload`) can put it on a file host.
- Cancelling a picker or the question sends nothing. If you leave the chat (or switch account)
  while the zip is made, nothing is sent.

## Why a command

Equicord zipped files as you dropped or picked them in the message box, folders included. Sunbird
has no hook that hands a plugin the files staged in the message box (fork change I), so a command
with a picker per file stands in. Folders can't be picked. Sunbird reads each picked file up to
25 MB and sends at most 256 MB at once.

## Settings

| Setting | Default |
|---|---|
| Kinds to zip | `.psd,.blend,.exe,.dmg,.app,.apk,.iso` (Equicord's) |
| Your upload limit | 10 MB (free) |
| Shrink files | on |
| Ask before sending | on |

Ships off, since it sends messages as you.

## Sunbird builds and what is proven

Builds against fork `df168463` (the several-files picker, sunbird#25, is Linux only there). The zip
writer is plain code in `src/logic.rs`; a zip it wrote with shrunk, stored and empty files was
opened and checked by Python's `zipfile`. Not yet tried with a real send.

## Tests

`rustc --edition 2024 --test plugins/hc-auto-zipper/src/logic.rs --crate-name hc_auto_zipper --out-dir target/logic && target/logic/hc_auto_zipper`
