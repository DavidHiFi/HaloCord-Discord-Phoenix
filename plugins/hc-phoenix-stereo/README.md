# Phoenix Stereo (hc-phoenix-stereo)

True stereo microphone audio at up to 510 kbit/s in Discord Phoenix, through a small native
library (`native/`) that carries 99f9's [PhoenixStereo](https://github.com/99f9/PhoenixStereo)
hook. Windows on x86-64 only. The plugin loads on, but **Phoenix Stereo** is off: with it off the
native library is never loaded and Discord's voice is left exactly as it is.

Phoenix's voice engine hands the microphone to Opus as mono. The hook finds the encoder setup in
`discord_media_core.dll` by pattern on every start (never a fixed address) and keeps the left and
right channels apart at a fixed 510 kbit/s. Its settings are gain (-12 to 30 dB), constant bit
rate, CELT-only mode, music signal, fullband, DTX off, encoder effort, sample depth, the APM
stereo guard and PhoenixStereo's overlay.

Because the hook locates its targets at runtime, it keeps working across Discord updates while
the plugin is enabled.

## Building

```powershell
plugins\hc-phoenix-stereo\build-native.ps1      # builds the hook and the library, writes native.sha256
cargo hcs build hc-phoenix-stereo
cargo hcs install hc-phoenix-stereo
```

`native.sha256` pins the library the plugin will load. Sunbird looks for `native/<sha256>.dll` in
its home first and never downloads it (the URL in `src/lib.rs` is a placeholder), so build it
yourself: the script builds 99f9's hook from `$PhoenixStereo` (default: the `PhoenixStereo`
folder beside this repo, or `$env:PHOENIX_STEREO_DIR`), embeds it in the wrapper, writes the hash and saves
the copy in Sunbird's home. At runtime the wrapper writes the hook and `phoenix_stereo.ini`
beside itself, and the hook logs to `phoenix_stereo.log` there.

## Credits and licence

The stereo engine is [PhoenixStereo](https://github.com/99f9/PhoenixStereo) by 99f9, MIT
licensed: Copyright (c) 2026 99f9. The plugin and its native wrapper are EUPL-1.2, like the rest
of this repo.
