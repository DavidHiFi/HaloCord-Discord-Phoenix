# Voice Move Alerts

Voice Move Alerts checks your current voice channel and can show a one-time alert if you move or disconnect. Look for its bell in Panel Layout.

## Use it

1. Enable **Voice Move Alerts** in **HaloCord Settings → Plugins**. It is off on a fresh install and starts unarmed every time it loads.
2. Open **Voice Move Alerts** from the bell next to your account or use **Open Voice Move Alerts** in the plugin's settings. Panel Layout hides the bell by default. To show it, remove `hc-anti-move` from **Hidden buttons** in Panel Layout.
3. Read the current channel in the panel. It shows the cached channel name when available, with the channel ID as a fallback. Choose **Arm here** while connected to watch that channel. Reopening the panel checks it again.
4. After a move or disconnect, open the bell to read the alert. Choose **Dismiss alert**, or **Re-arm here** once you're connected to the channel you want to watch. Choose **Disarm** to end a watch early. **Close** and Escape leave the watch or alert as it is.

The bell uses the account panel's active colour while armed. An unread alert adds an exclamation mark to the bell. Panel Layout owns the panel size, active colour and button order.

## Settings

- **Alert me about** supports **Moves and disconnects**, **Moves only** and **Disconnects only**. A watch ends on the first observed change, including changes filtered out by this setting.
- **Show a brief message** also shows the alert as a toast inside Discord. Switch it off to keep automatic alerts in the panel. The panel holds one unread alert at a time.

HaloCord saves your alert preferences. The watch and unread alert live in memory for this plugin session and clear when you switch accounts, unload the plugin or close Discord.

## What it reads

The plugin reads your current connection and listens for updates about your own voice state while armed. Discord controls every join, move and disconnect. The alert describes the first observed change, including moves you made yourself, and cannot identify who caused it. Opening the panel also compares the current channel with the watched channel if a live update was missed.

The SDK supplies the voice snapshot, the filtered voice event and an optional channel name from the local cache. The plugin uses those values only for the current watch and its local UI. Alerts contain no channel names or IDs.

## Offline checks

Run the state tests without Discord from this folder.

```powershell
rustc --edition 2024 --test -C debuginfo=0 src/logic.rs -o voice-move-alerts-tests.exe
.\voice-move-alerts-tests.exe
Remove-Item -LiteralPath .\voice-move-alerts-tests.exe, .\voice-move-alerts-tests.pdb -ErrorAction SilentlyContinue
```
