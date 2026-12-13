# What HaloCord-Sunbird is

HaloCord-Sunbird is a plugin repository for [Sunbird](https://github.com/sunbird-tools/sunbird), the mod for Discord's native desktop client. It is not a Discord client of its own.

- It holds every HaloCord plugin Sunbird lacks, ported to Sunbird's plugin interface.
- It holds enhanced versions of Sunbird's own plugins where HaloCord's did more.
- It ships no releases. The repository index on the `catalog` branch is the delivery, and users add it once in Sunbird's Plugin Catalog with **+ Repository**.
- DavidHiFi is the main author, with ports and fixes from SickoHours, Zak, Kurtzon, Biszare, sirseags-dev and other contributors.

## Where things live

| What | Where |
|---|---|
| Plugin source | `plugins/hc-<name>/`, one folder each |
| The index Sunbird reads | The `catalog` branch: `index.json` beside every plugin |
| Port state and what is left | `docs/handoff/README.md` and `docs/handoff/still-missing.tsv` |
| What can and cannot port | `docs/port-plan.md` |
| How to build, test and contribute | `CONTRIBUTING.md` for people, `AGENTS.md` for agents |

## How it is kept healthy

Every push to `main` rebuilds all plugins and republishes the index. A weekly job rebuilds against the newest Sunbird commit and opens an issue when a plugin stops building or the index falls behind. Nothing is released by hand.

## Rules that do not change

- Plugins that act on the account ship switched off and ask before acting.
- Nothing that tracks people, runs the account like a bot, spams, impersonates or handles tokens is ported.
- Every plugin is proved in a real Sunbird before its port row is closed.
