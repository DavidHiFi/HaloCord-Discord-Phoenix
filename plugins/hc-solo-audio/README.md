# Solo Audio

Listen to one person or a saved group in your current voice call. Solo Audio changes what you hear on this device.

- Enable **Solo Audio** in **HaloCord Settings → Plugins**, then open it beside your account controls. Select a person in the call or a saved group with at least one member present. The current choice stays highlighted.
- Open **Manage groups** to create, edit or delete saved groups and set their members and volume limits. You can edit saved groups between calls.
- Open **Settings** to set how quiet the rest of the call gets, keep friends audible, or choose whether pressing the same pick again stops soloing.
- Use **Stop solo** from any view of the panel. If a volume could not be restored, use **Retry restore**. You can also start or stop a solo from supported user menus.
- Turn off **Show Solo Audio button** in the plugin settings to hide the account button. It shows by default. **Open Solo Audio** and **Stop Solo Audio** remain available in the plugin settings. Use Stop before disabling the plugin.

Solo Audio restores the previous mix when you stop, switch targets or leave the call. It keeps manual volume changes you make during a solo and retries an incomplete restore from its recovery record.

The standalone tests use an in-memory volume store. Run these commands in PowerShell from the repository root.

```powershell
rustc --edition 2024 --test plugins/hc-solo-audio/src/logic.rs -o "$env:TEMP/hc-solo-audio-test.exe"
& "$env:TEMP/hc-solo-audio-test.exe"
```
