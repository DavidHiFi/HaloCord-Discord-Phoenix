# Contributing to HaloCord-Sunbird

Thanks for helping. Bug reports, ideas for plugins to bring across, and pull requests are all welcome.

If you use a coding agent, point it at [AGENTS.md](AGENTS.md): it has this same workflow with every detail an agent needs.

## Set up on Windows

1. Install [Git](https://git-scm.com) and [Rust with rustup](https://rustup.rs), picking the MSVC toolchain, then run `rustup default stable-x86_64-pc-windows-msvc`. You also need the Visual Studio C++ build tools, which the installer offers to fetch.
2. Install [Sunbird](https://sunbird.tools) and sign in to Discord through it once.
3. Clone the repo, then install the pinned plugin toolchain: `cd plugins`, `rustup toolchain install`, `cd ..`.
4. Build every plugin with `cargo hcs build`. The first run also fetches Sunbird's `plugin-pack` and Binaryen's `wasm-opt` into `.tools/`.

On Linux and macOS the same steps work with the default `stable` toolchain. Only for the Stream Deck keys do you also need Node.js 24 or newer and the Stream Deck app 6.5 or newer.

## Build, test and load

| Command | What it does |
|---|---|
| `cargo hcs build` | Builds every plugin into `dist/`. Add `--dev`, or plugin names to build only those. |
| `cargo hcs install` | Loads the plugins into Sunbird, or copies them in to load on the next start. |
| `cargo hcs status` | Says whether Sunbird's developer shell is up. |
| `cargo test` | Tests the shared logic and the build tool. |
| `cargo clippy --all-targets` | Lints them. Warnings fail the checks, so run it before you push. |
| `node --test streamdeck/test/` | Tests the Stream Deck keys. No Discord needed. |

After installing, turn the plugin on in **User Settings > Sunbird Settings > Plugins** and try every part of it. Each plugin's own `logic.rs` tests build and run the same way `cargo test` does; see AGENTS.md.

## Sending a pull request

1. Branch from `main` as `<type>/<short-name>` (`feat`, `fix`, `docs` or `chore`), for example `feat/hc-watch-user`.
2. For a new plugin, copy the closest existing plugin. Its name starts with `hc-`; every `hc-*` folder is built, so there is no list to add it to. Follow "Adding a new plugin" in AGENTS.md.
3. Make every label, colour, size, time and on/off choice a setting with a plain title, a one-line description and a sensible default.
4. Keep logic that needs no Discord in `src/logic.rs` (or `crates/hcs-logic`), with tests. Match the code around you: 3-space indent, lines up to 100 characters.
5. Keep the branch rebased on `main` while the pull request is open.

Before you push, check:

- One change per pull request, and `cargo test`, `cargo clippy --all-targets` and `cargo hcs build` all pass.
- You loaded the plugin in a real Sunbird and used every row, command and setting it adds. Say how in the description.
- A new plugin has `[package.metadata.hcs]` (section and blurb) in its `Cargo.toml`, and every user-facing change has a note in `changes/<branch-or-plugin>.md`.
- The blurb is one short plain sentence a non-coder gets, like `**Name:** Shows how long ago someone went offline.` End it with `Off at first.` when the plugin starts switched off.
- The diff leaves `README.md`'s plugin list, `CHANGELOG.md` and the `members` line in `plugins/Cargo.toml` alone. A job writes those after the merge.
- No tokens, logs with tokens, Discord files or personal paths in the diff. Small commits, each with a short plain subject. Never commit build output (`dist/`, `target/`, `.tools/`).

Pull requests merge as a real merge commit once every check passes, and the branch is deleted afterwards. `main` is never force-pushed. A twice-daily upkeep job may move the Sunbird pin on `main` at any time, so rebase on it when your pull request conflicts.

## Reporting a bug

[Open an issue](https://github.com/DavidHiFi/HaloCord-Sunbird/issues/new) with what you did, what you expected, your Sunbird and Discord Phoenix versions, the plugin's lines from the Runtime Console or a screenshot, and Phoenix's log (`discord-desktop.log` in `%LOCALAPPDATA%\DiscordPhoenix\logs`) if it crashed.

Never attach anything that holds your Discord token: request headers, cookies, Sunbird's `debug-shell-token` or Discord's local storage. If a token ever lands in an issue, change your Discord password at once.

## Suggesting a feature

Open an issue that says what you want and why. Name and link any HaloCord, Vencord or BetterDiscord plugin you miss, and check the [Sunbird catalog](https://sunbird.tools) first. What is still to port, and what cannot come across, is in [docs/port-plan.md](docs/port-plan.md).

## License

HaloCord-Sunbird is released under the [EUPL-1.2](LICENSE), the same license as Sunbird. By contributing, you agree that your work is released under it too. Be kind and assume good intent.
