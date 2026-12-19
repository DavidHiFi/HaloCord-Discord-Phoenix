# Pin DMs (hc-halo-pin-dms)

**Pin DM** and **Unpin DM** appear in a person's menu. Once you have several pins, use
**Move pinned DM up** or **Move pinned DM down** to change their order in `/pinned`. The pin
mark appears after a pinned person's name in the DM list and in member lists.

In a DM or group DM, run `/pinned` with `action` set to `pin`, `unpin`, `up` or `down` to change
that chat's pin. Run `/pinned` without an action to get links to all your pinned chats in order.

The main DM list still follows its usual last-message order. The original plugin's categories and
sidebar controls require a hook into that list.

## HaloCord builds and what is proven

The initial port loaded on Linux. The new menu and slash-command controls still need a client check.

## Tests

`rustc --edition 2024 --test plugins/hc-halo-pin-dms/src/logic.rs --crate-name hc_halo_pin_dms --out-dir target/logic && target/logic/hc_halo_pin_dms`
