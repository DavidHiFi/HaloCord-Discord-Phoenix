# Follow User

Follow User starts off. Enable it in **HaloCord Settings → Plugins**, then open **Follow User** in the user area to see people in your current call.

**Follow User button in the account panel** is on by default. Switching it off hides that shortcut immediately. While a companion is selected, the button at the top opens the same panel even if the account shortcut is hidden.

- **Follow** picks one person as your companion for the call. **Unfollow** turns it off.
- **Pin** keeps a person at the top of the list for this call. **Unpin** removes the pin.
- After opening the panel, right-click someone from that call for the same actions. **Refresh** updates the list. Follow User checks the roster again before applying a choice.

The panel and pins belong to your current call. They reset when you leave, change calls, switch accounts or reload the plugin. The top button goes away when the selection clears. If a companion leaves first, open the panel or press **Refresh** to clear that selection. Use Discord’s own voice controls to change channels.

The plugin reads the account’s active voice roster on demand and checks names in the local cache for those participants only. It listens for the account’s own voice updates to clear call state. The TestCord panel and user-menu labels were used as a UI reference for an independent implementation.

## Integration checks

- Enable the plugin with default settings and confirm only the account shortcut is visible. Turn the shortcut off and on again and confirm it updates without a restart.
- In a test call, select a companion from the panel or user menu. Confirm the account button highlights and the top button opens the picker. Turn the account shortcut off and confirm the top button still opens the picker.
- Start each check with a companion selected. Unfollow, refresh after the companion leaves, leave the call, move calls or switch accounts. Confirm that each clears the top button.
- Disable the plugin with a companion selected. Confirm the buttons and any open picker disappear. Re-enable it and confirm the account shortcut follows its saved setting and the top button stays hidden.
- Check the title bar and the channel toolbar fallback. Check the fallback on a channel that shows Discord’s member list button.
