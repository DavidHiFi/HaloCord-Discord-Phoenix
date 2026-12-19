# Pin DMs (hc-halo-pin-dms)

PinDms for Discord Phoenix. **Pin DM** and **Unpin DM** in a person's menu, a pin after a pinned
person's name in the DM list (and in member lists), and `/pinned` for links that open each pinned DM.

Phoenix orders its DM list by each DM's last message and has no hook to put DMs first, and changing
a DM's last message id would mark it unread and ack the wrong message, so pinned DMs are marked and
listed rather than moved.

## HaloCord builds and what is proven

Works on stock Sunbird. Loads and runs on Sunbird 0.8.1 with Discord Phoenix
2.0.100825 on Linux with no plugin errors. Not yet used by a person.

## Tests

`rustc --edition 2024 --test plugins/hc-halo-pin-dms/src/logic.rs --crate-name hc_halo_pin_dms --out-dir target/logic && target/logic/hc_halo_pin_dms`
