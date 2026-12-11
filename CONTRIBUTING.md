# Contributing to HaloCord-Sunbird

Thanks for helping. Bug reports, ideas for plugins to bring across, and pull requests are all welcome.

If you use a coding agent, point it at [AGENTS.md](AGENTS.md). It holds the same workflow with every detail an agent needs.

## What you are working on

HaloCord-Sunbird rebuilds HaloCord's plugins for [Sunbird](https://github.com/sunbird-tools/sunbird), a mod for Discord Phoenix (Discord's own native desktop client). Most plugins are small Rust crates built for WebAssembly. One, the Stream Deck plugin's Discord half, is JavaScript. There is no web page inside Phoenix, so plugins are rewritten from scratch rather than copied.

## Set up from zero on Windows

1. Install [Git](https://git-scm.com).
2. Install Rust with [rustup](https://rustup.rs) and pick the MSVC toolchain when it asks. It needs the Visual Studio C++ build tools, which the installer offers to fetch. Then run `rustup default stable-x86_64-pc-windows-msvc`.
3. Install [Sunbird](https://sunbird.tools). Its launcher installs Discord Phoenix too. Sign in to Discord through it once.
4. Clone the repo: `git clone https://github.com/DavidHiFi/HaloCord-Sunbird` and open a terminal in it.
5. Install the plugin toolchain: `cd plugins`, then `rustup toolchain install`, then `cd ..`. It reads `plugins/rust-toolchain.toml` and installs the pinned nightly with the `wasm32-unknown-unknown` target and the Rust source.
6. Build every plugin: `cargo hcs build`. The first run also installs Sunbird's `plugin-pack` and downloads Binaryen's `wasm-opt` into `.tools/` (it uses the `curl` and `tar` that come with Windows 10 and 11). The plugins land in `dist/`.
7. Only if you work on the Stream Deck keys: install [Node.js](https://nodejs.org) 24 or newer and the Stream Deck app 6.5 or newer.

On Linux the same steps work with the default `stable` toolchain; Sunbird's folder is `~/.local/share/discord-phoenix/sunbird` (`$XDG_DATA_HOME/discord-phoenix/sunbird` when that is set). On macOS it is `~/Library/Application Support/libdiscord/sunbird`. `LIBDISCORD_DATA_DIR` moves it on both, as in Sunbird's own `scripts/dev-linux.sh` and `dev-macos.sh`.

## Build, test and install

| Command | What it does |
|---|---|
| `cargo hcs build` | Builds every plugin into `dist/`. Add `--dev` to keep panic messages, or plugin names to build only those. |
| `cargo hcs install` | Loads the built plugins into Sunbird. With Sunbird's developer shell on they load at once; otherwise they are copied in and load the next time Sunbird starts. |
| `cargo hcs status` | Says whether Sunbird's developer shell is up. |
| `cargo hcs list` | Names the plugins the build will make. |
| `cargo test` | Tests the shared logic and the build tool. |
| `cargo clippy --all-targets` | Lints them. |
| `rustc --edition 2024 --test plugins/hc-<name>/src/logic.rs --crate-name hc_<name> --out-dir target/logic` | Builds one plugin's own logic tests; then run `target/logic/hc_<name>`. |
| `node --test streamdeck/test/` | Tests the Stream Deck keys against stand-in hosts. No Discord needed. |

After `cargo hcs install`, turn the plugin on in **User Settings > Sunbird Settings > Plugins** and try every part of it. The JavaScript plugin `hc-deck` is not handled by `cargo hcs`: `streamdeck/install.ps1` installs it, or copy `plugins/hc-deck/hc-deck.js` into `%LOCALAPPDATA%\DiscordPhoenix\sunbird\plugins`.

## Making a change

1. Make a branch from `main` named `<type>/<short-name>`, where the type is `feat`, `fix`, `docs` or `chore`. For example `feat/hc-watch-user`.
2. For a new plugin, copy the existing plugin closest to yours and follow "Adding a new plugin" in [AGENTS.md](AGENTS.md). Its name starts with `hc-`. Every `hc-*` folder is built, so there is no list to add it to.
3. Make every label, colour, size, time and on/off choice a setting with a plain title, a one-line description and a sensible default.
4. Put logic that needs no Discord in the plugin's `src/logic.rs` (or `crates/hcs-logic` when plugins share it), with tests.
5. Match the code around you: 3-space indent, lines up to 100 characters, comments only where the reason is not obvious.
6. Keep your branch rebased on `main` while the pull request is open.

## Pull request checklist

- [ ] One change per pull request.
- [ ] `cargo test` passes.
- [ ] `cargo clippy --all-targets` raises nothing new.
- [ ] `cargo hcs build` passes.
- [ ] The `logic.rs` tests of each plugin you touched pass.
- [ ] `node --test streamdeck/test/` passes, if you touched `streamdeck/` or `hc-deck`.
- [ ] You loaded the plugin in a real Sunbird and used every row, command and setting it adds. Say how in the description.
- [ ] Every new choice is a setting with a title, description and default.
- [ ] A new plugin has `[package.metadata.hcs]` (section and blurb) in its `Cargo.toml`, the blurb's bold name as `name: "..."` in its plugin attribute, and every user-facing change has a note in `changes/<branch-or-plugin>.md`.
- [ ] The blurb is one short plain sentence a non-coder gets, like `**Name:** Shows how long ago someone went offline.` No code words (menu row, proxy, raw data, regex, script plugin). End it with `Off at first.` when the plugin starts switched off.
- [ ] The diff leaves `README.md`'s plugin list, `CHANGELOG.md` and the `members` line in `plugins/Cargo.toml` alone. A job writes those after the merge, so pull requests never clash on them.
- [ ] No tokens, logs with tokens, Discord or Phoenix files, or personal paths in the diff.

## Commit style

- A short subject that says what changed, in plain words: `Voice Count: port HaloCord's VoiceCount to Sunbird`, `Fix Copy Media Link on forwarded messages`.
- A body only when the reason is not obvious from the change.
- No em dashes; commas, colons and parentheses read better.
- Small commits. Never commit build output (`dist/`, `target/`, `.tools/`).

## How reviews and merges happen

- The maintainer reviews every pull request. Expect questions or small change requests.
- A pull request merges only when every check passes, as a real merge commit, and its branch is deleted afterwards. `main` is never force-pushed.
- GitHub runs the same checks on every pull request (the `Checks` workflow). Run them locally first, paste what you ran, and wait for `Checks` to go green before asking for a merge. Clippy warnings fail the run.

## Automation you will see

A scheduled upkeep job runs twice a day. It watches Sunbird releases, the Discord Phoenix build Sunbird is tested with (<https://assets.sunbird.tools/discord.json>), the maintainer's Sunbird fork against upstream, the Sunbird version this repo builds against, open pull requests, issues, branches, workflow runs and Dependabot alerts here and on the fork, new plugins in the Sunbird catalog, and the health of a real install.

It rebases the fork, moves this repo's Sunbird pin forward when every check passes, merges green Dependabot pull requests and the maintainer's own branches, and reports the rest to the maintainer.

For you this means:

- Commits that move the Sunbird pin can land on `main` at any time. Rebase on them.
- A pull request that conflicts with `main` waits until you rebase it.
- Your pull request is always reviewed by a person.

## Reporting a bug

[Open an issue](https://github.com/DavidHiFi/HaloCord-Sunbird/issues/new) and include:

1. What you did, what you expected, and what happened instead.
2. Your Sunbird version and Discord Phoenix build (both show in User Settings), and the plugin's version.
3. The plugin's lines from Sunbird's Runtime Console (User Settings > Sunbird Settings), or a screenshot.
4. If Discord crashed or a plugin would not load: Phoenix's log, `discord-desktop.log` in `%LOCALAPPDATA%\DiscordPhoenix\logs`. Read it first and cut anything that looks like a token.

Never attach anything that holds your Discord token or session: request headers, cookies, Sunbird's `debug-shell-token`, or anything from Discord's local storage or `store` folder. If a token ever ends up in an issue, change your Discord password at once, which signs every session out.

## Suggesting a feature

Open an issue that says what you want to do and why. If it is a HaloCord, Vencord or BetterDiscord plugin you miss, name it and link it. Check the [Sunbird catalog](https://sunbird.tools) first; plugins Sunbird already has are not ported again.

## Plans for the future

The full list, with what cannot come across and why, is in [docs/port-plan.md](docs/port-plan.md).

1. **The rest of HaloCord's plugins.** Still to port: Direct Message Opener, Watch User, More User Tags and the Staff tag, Mute All Servers (off by default, with a confirm), Pause Invites Forever, Sort Friends, Fix File Extensions, Download All, Embedded URLs, Auto Camera Off and Lyrics Status.
2. **Stereo voice in Voice & Video.** Stereo, bitrates up to 510 kbps, music mode, gain and encoder controls live in the maintainer's Sunbird fork, drawn inside Discord's own Voice & Video page. Next: extra mics and speakers, an equaliser, and the capture-side switches that the current Discord build does not expose yet.
3. **Stream Deck keys.** Mute, deafen, camera, screen share, push to talk, voice mode, leave, and the fake voice keys all work. Fake stream waits until Phoenix lets a plugin announce a stream.
4. **Upstreaming to Sunbird.** Changes every Sunbird user would want go to [sunbird-tools/sunbird](https://github.com/sunbird-tools/sunbird) as pull requests: a slot for plugins inside the Voice & Video page, typed user flags for name tags, and a typed presence update event.
5. **A first release** with every plugin as its own download, checksums and VirusTotal results.

## Code of conduct

Be kind and assume good intent. Harassment, slurs and personal attacks are not welcome here and get removed.

## License

HaloCord-Sunbird is released under the [EUPL-1.2](LICENSE), the same license as Sunbird. By contributing, you agree that your work is released under it too.
