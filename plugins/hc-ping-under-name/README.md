# Ping Under Name

Moves the call ping readout from underneath the call timer to directly
underneath your name in the bottom left corner, and hides the original
readout in the voice panel.

## Why a script plugin

Hiding a named Discord view exists only on the JavaScript side
(`phoenix.ui.patchView`). The Rust plugin interface cannot hide Discord's
own ping view. Drawing the reading underneath the account row is done by
Sunbird's own user panel instead: rows drawn around
`discord_desktop::ui::user_panel_view::PanelView` land at that view's root
(top-left of the sidebar), not under the name, so this plugin only hides
the chip and the client draws the text.

## How it works

- Hides Discord's ping chip (`PingChip`) with a view patch.
- Sunbird's user panel polls the client's own `voice_state` command and
  draws `Ping <n> ms` as plain text under the account row while you are in
  a call. Outside a call there is no row.

## Settings

- **Move the ping under your name** (on): hides the original ping chip.
  Turning it off brings the original chip back (the row under your name
  stays, as it is drawn by Sunbird itself).
