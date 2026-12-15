# Ping Under Name

Moves the call ping readout from underneath the call timer to directly
underneath your name in the bottom left corner, and hides the original
readout in the voice panel.

## Why a script plugin

Drawing around a named Discord view exists only on the JavaScript side
(`phoenix.ui.patchView`). The Rust plugin interface can read the ping
(`voice.state`) and draw panels above the account row, but it cannot hide
Discord's own ping view or draw underneath the account row. So the part
that moves the readout has to be JavaScript, while the reading itself comes
from the client's own `voice_state` command.

## How it works

- Hides Discord's ping chip (`PingChip`) with a view patch.
- Draws `Ping <n> ms` after
  `discord_desktop::ui::user_panel_view::PanelView`, which renders the
  account row, so the reading lands underneath your name.
- Reads `voice_state` on a timer (setting, default every 5 seconds) and
  only redraws when the text changes. Outside a call the row stays empty.

## Settings

- **Move the ping under your name** (on): turns the move on or off. Turning
  it off brings the original ping back.
- **How often to read the ping (ms)**: refresh interval, clamped between
  2 and 30 seconds.
