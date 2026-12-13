# No Onboarding (hc-halo-no-onboarding)

HaloCord's NoOnboarding on Sunbird: answers a server's onboarding questions for you, so you get
its channels without clicking through the welcome screens.

## Use it

- **Skip Onboarding** on a server's right-click menu answers that server's questions now.
- With **Answer when you join** on, the questions are answered as soon as you join a server.

## How it works

- It reads the questions with `GET /guilds/{id}/onboarding` and sends the answers with
  `POST /guilds/{id}/onboarding-responses`, falling back to `PUT` when Discord refuses the POST
  (a member who answered before). Every question and choice is marked as seen.
- Answers are picked the way TestCord's version does: one random choice for every question
  (**Pick random answers**, on at first, so strict servers see a normal answer), or only the
  required questions with their last choice.
- A join is a `GUILD_CREATE` whose join time is under 10 minutes old, that is not a preview, and
  whose member flags don't say onboarding is done. Each server is answered once per run this way.

## Settings

| Setting | Default | What it does |
|---|---|---|
| Pick random answers | on | Answer every question at random. Off: only required ones, with their last choice. |
| Answer when you join | on | Answer as soon as you join a server. |
| Row label | Skip Onboarding | The row on a server's menu. |
| Say when done | on | A short note once the questions are answered. |

## Not covered

- Phoenix may still draw its onboarding screen for a moment after joining. Skipping the screen
  itself needs a hook into it, which Sunbird does not have.
- The answers can give you roles and channels on the server, the same as answering by hand. That
  is why the plugin starts switched off.

## Sunbird builds and what is proven

Builds against the pinned fork (`df168463`). Not yet used on a real install.

## Tests

`rustc --edition 2024 --test plugins/hc-halo-no-onboarding/src/logic.rs --crate-name hc_halo_no_onboarding --out-dir target/logic && target/logic/hc_halo_no_onboarding`
