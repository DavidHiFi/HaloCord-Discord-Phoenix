# Disable Compression (hc-disable-compression)

TestCord's DisableCompression on Sunbird: pictures and videos go to the chat exactly as they are on
your disk, without Discord shrinking or converting them first.

- `/sendraw 1` (any number from 1 to 10) asks for that many files one after another, asks
  "Send cat.png (2.4 MB) here as it is?" and sends them to the open chat as you, in one message.
  `text:` adds a message, `spoiler:` hides the files behind a spoiler.
- `/sendraw pick` takes several files from one picker. Sunbird's several-files picker only works
  on Linux desktop for now; on Windows and macOS it picks nothing and says to use `/sendraw 3`.
- A file over your upload limit is not sent; Big File Upload (`/bigupload`) can put it on a file
  host instead.
- Cancelling a picker or the question sends nothing. If you leave the chat (or switch account)
  before it sends, nothing is sent.

## Why a command

The web plugin stopped Discord's web client from turning pictures into WebP before upload. The
native client does the same kind of work on its own side: it can turn pictures into WebP (behind
one of Discord's experiments), shrinks GIFs to fit the upload limit, and re-encodes videos. Sunbird
has no hook into the files staged in the message box, and the bytes go straight to Discord's
storage, so a plugin can't stop that step (fork change I). This command reads the files itself and
sends them in the message request, so Discord's own shrinking never sees them. Files you drop or
paste in the message box still go through Discord's normal path. Sunbird reads each picked file up
to 25 MB.

## Settings

| Setting | Default |
|---|---|
| Your upload limit | 10 MB (free) |
| Ask before sending | on |

Ships off, since it sends messages as you.

## Sunbird builds and what is proven

Builds against the current pin. The send goes through the same message route Auto Zipper and Long
Message to File use. Not yet tried with a real send.

## Tests

`rustc --edition 2024 --test plugins/hc-disable-compression/src/logic.rs --crate-name hc_disable_compression --out-dir target/logic && target/logic/hc_disable_compression`
