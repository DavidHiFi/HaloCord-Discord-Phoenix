# Vencord and Equicord settings parity: host gaps

Original settings that a port cannot honour until Sunbird gains the named host piece. Found
while matching each port's settings to its original (round 4, 2026-12-15).

| Original | Setting (default) | Port | Needs |
|---|---|---|---|
| ToastNotifications | position (bottom-left), timeout (5), opacity (100), maxNotifications (3) | hc-toast-notifications | `ui.notify` options for corner, lifetime, opacity and a stack cap; it only takes `sticky` today |
| ToastNotifications | disableInStreamerMode (true) | hc-toast-notifications | a streamer-mode read in `host` |
| ToastNotifications | guild notification level and muted channels (no setting; the original obeys them) | hc-toast-notifications | a read of the user's guild and channel notification settings, so "All messages" servers and muted DMs are handled |
| VoiceButtons | muteSoundboard (true) | hc-voice-buttons | `voice.set-soundboard-muted(user, bool)` |
| VolumeBooster | multiplier (2) | hc-volume-booster | the `volume-boost` tweak taking a multiplier instead of a fixed 400% |
| FixImagesQuality | originalImagesInChat (false) | hc-fix-images-quality | the `original-images` tweak capping chat images at 2000x1200 unless the image is opened |
| VoiceMessages | noiseSuppression (true), echoCancellation (true) | hc-voice-messages | `voice-message-record` (already in still-missing.tsv) with those two capture options |
| AlwaysTrust | domain (true), file (true), noDeleteSafety (true), confirmModal (false) | hc-always-trust | per-switch tweaks; the single tweak covers links and files together |
| AdvancedPermissions | simplifiedCard | hc-advanced-permissions | a permissions-card view switch |
| GifMaker | all | none | a frame encoder and a canvas in the image viewer; not portable as a wasm plugin |
