# Handoff: where the plugin port stands

Written 11 December 2026 when DavidHiFi handed the work to [Biszare](https://github.com/Biszare).
Updated 10 December 2026 after the first full work session.
Start here. Everything below is on GitHub, nothing lives only on DavidHiFi's PC.

## The goal

Every HaloCord, TestCord, Equicord and Vencord plugin DavidHiFi used should work in Sunbird (Discord's native Phoenix client), none missing.
On top of that: the stereo patcher inside Voice & Video, the Stream Deck functions, a native title bar with glass and the Catppuccin Mocha icon, and no white-out or see-through glitches.

## Where it stands

- `main` has 256 plugins, all building and passing the checks.
- 78 plugins are still missing. They are in [still-missing.tsv](still-missing.tsv). The triage in [triage-2026-12-10.md](triage-2026-12-10.md) sorts each row into buildable now, partly buildable, or needs a new fork hook (and names the hook).
- [queue-x.tsv](queue-x.tsv) and [queue-y.tsv](queue-y.tsv) are the next two work queues, split so two people or agents can work side by side without touching the same files.
- 23 plugins landed on 10 December in pull requests #34 to #45: Close All DMs, Better Joined Date, Quest Completer, Fix File Extensions, Better User Tools, DM Read Receipt, Voice VU Meters, No Typing Animation, Halo Keybinds, Jump To, Find Reply, Direct Message Opener, Last Active, Follow User, Solo Audio, Random Voice, Anti Move, Voice Rejoin, Follow Majority, Mod Alert (camera off), Custom RPC, Animated Status and Keep Current Channel.
- The fork moved to `09630b2` and the plugin repo now builds against it. The installed app on Biszare's PC runs that loader with 224 plugins. Server Search is held out until its startup crash is proven fixed. The cause is found and fixed in fork PR #12: the server-list slot threw away a button's icon and built an empty text element from Server Search's blank label on every frame. The plugin needs no change; a live check in Discord is still to do.

## The two repos

- This repo, [DavidHiFi/HaloCord-Sunbird](https://github.com/DavidHiFi/HaloCord-Sunbird): the plugins, themes and the Stream Deck plugin.
- The fork, [DavidHiFi/sunbird](https://github.com/DavidHiFi/sunbird): Sunbird itself with the extra hooks plugins need. Real Sunbird bugs go upstream to `sunbird-tools/sunbird`.

## Open pull requests

None. Every pull request opened up to #45 is merged. SickoHours has no open pull request or issue in either repo.

## Work in progress

These branches are pushed. They are not finished, and neither is ready to merge as it stands.

| Repo | Branch | What is in it |
|---|---|---|
| sunbird fork | `hook-h-composer-read` | Probe for the composer read hook (hook H). It reaches the live entity state through `modal::entity_state` and logs it. The plugin-facing hook is not written yet. |
| plugins | `fix/server-search-startup` | Superseded by fork PR #12, which fixes the real cause in the server-list slot. Kept until the live check passes. |

The branches named in the previous handoff are merged or superseded: `hooks-a`, `hooks-b`, `hooks-c`, `hooks-voice`, `wave4-x`, `wave4-y`, `porter-3c`, `porter-5d`, `feat/voice-plugins`, `qa` and `ven-qz`. Start from `main`.

## How to carry on

1. Pick the WIP branch above, or a row in `queue-x.tsv` or `queue-y.tsv`. The second column says which fork hook it needs.
2. Build the hook in the fork first, on its own branch, and open a PR there.
3. Port the plugin here as `plugins/hc-<name>`. Copy the shape of a finished plugin that uses a similar hook.
4. Give it a plain one-line blurb (what it does for the user, no code words). `cargo hcs readme` rebuilds the README list.
5. Open a PR. Merge it yourself once it is green.

The briefs the agents worked from are in [notes/](notes/). The most useful ones:

- [WAVE4-BRIEF.md](notes/WAVE4-BRIEF.md) and [PORTER-BRIEF.md](notes/PORTER-BRIEF.md): how a port is done, step by step.
- [sdk-surface.md](notes/sdk-surface.md): what a Sunbird plugin can and cannot do.
- [hooks-a.md](notes/hooks-a.md), [hooks-b.md](notes/hooks-b.md), [voice-hooks.md](notes/voice-hooks.md): which fork hooks exist and which plugins each one unlocks.
- [vencord-equicord.tsv](notes/vencord-equicord.tsv) and [testcord-halocord-own.tsv](notes/testcord-halocord-own.tsv): the full parity sheets, one row per plugin.
- [sunbird-builtin.tsv](notes/sunbird-builtin.tsv): plugins Sunbird already does itself, so they are not ported.

File paths in the notes (like `H:\` or `D:\Agent Work`) are DavidHiFi's PC. Read them as "the local checkout".

## Rules for this repo

- Merge with a real merge commit: `gh pr merge <n> --merge --match-head-commit <sha>`.
- Never use `--auto`. There are no required checks, so it merges red PRs straight away.
- The checks are "Test and lint" (tests, `cargo clippy` with warnings as errors, `cargo hcs readme --check`) and "Build plugins". Both must be green before a merge.
- When a port is a friend's own work, commit it with them as the author so they show in GitHub's contributors list:
  - Kurtzon: `Kurtzon <106899549+kurtzonaudio@users.noreply.github.com>`
  - SickoHours: `SickoHours <140125502+SickoHours@users.noreply.github.com>`
  - Zak: `Zak <215701473+ZakJavaScript@users.noreply.github.com>`
- Merge SickoHours' PRs when they are green. Talk to him first if one breaks something.
- Never rewrite commits already on `main`.
- Fake Voice, Long Message to File, Navidrome RPC and Last.fm start switched off on purpose. Keep it that way.
- Never commit secrets. Plugin settings that hold a token use the `secret` setting type.
