# Fake Friends (hc-halo-fake-friends)

HaloCord's FakeFriends on Sunbird: shows anyone as your friend, or as a friend request from them,
on your screen only. Nothing about a fake is ever sent to Discord.

## Use it

- `/fakefriend add user:` shows that person as your friend. Add `request: true` to show a friend
  request from them instead.
- Accepting a fake request turns it into a fake friend. Removing a fake friend or ignoring a fake
  request takes it away, the same as for a real one.
- `/fakefriend remove user:` takes one away, `/fakefriend list` lists them and
  `/fakefriend clear` takes all of them away.

## How it works

- A fake is a `RELATIONSHIP_ADD` that Sunbird feeds to Discord's own handler, so it lands in the
  friends list like a real one. Taking it away feeds a `RELATIONSHIP_REMOVE`.
- Fakes are saved in the plugin's storage and shown again after each `READY`, and when the plugin
  is turned on while Discord is running. A refresh of the friends list keeps them too.
- Every request about a fake is stopped before it leaves: accepting, removing, blocking, nicknames
  and anything else on `/users/@me/relationships/{id}`, plus any request to the list itself whose
  body names a fake.
- You can't fake yourself, a bot, or someone you already have a real friendship, request or block
  with. When a real friendship or request with a fake's person shows up, the real one wins and the
  fake is forgotten. At most 200 fakes are kept.

## Settings

| Setting | Default | What it does |
|---|---|---|
| Say when you accept one | on | A short note when you accept a fake friend request. |

## Not covered

- Faking the friend count on profiles needs a hook into profiles (hook K), which Sunbird does not
  have yet.
- Sunbird has no hook for when a plugin is switched off, so the fakes stay on screen until Discord
  restarts. Run `/fakefriend clear` before switching it off: while it is off nothing stops the
  requests, so accepting a fake request would send a real friend request.
- Fakes show for every account signed in to Discord at once, because the events reach every
  account.

## Sunbird builds and what is proven

Builds against the pinned fork (`df168463`). Not yet used on a real install.

## Tests

`rustc --edition 2024 --test plugins/hc-halo-fake-friends/src/logic.rs --crate-name hc_halo_fake_friends --out-dir target/logic && target/logic/hc_halo_fake_friends`
