# Account Panel Server Profile (hc-halo-account-panel-server-profile)

HaloCord's AccountPanelServerProfile on Sunbird. In a server where you set a nickname or a server
picture, a one-line panel above your account row shows them. Where you have no server profile it
shows nothing, as HaloCord did. The picture is a setting.

The original swapped the profile popout a click on the account panel opened, and
put the other choice on a right click of it. Phoenix has no hook for either, so
this keeps the server name and picture as a panel just above the account row.

`current_place()` names no server on desktop Sunbird (its `Platform::here` fills only the
channel), so the plugin finds the open server from the channel's row in Phoenix's cache (its key is
`<server id, 20 digits>:<channel id, 20 digits>`).

## Sunbird builds and what is proven

Works on stock Sunbird. Seen working on Sunbird 0.8.1 with Discord Phoenix
2.0.100825 on Linux: the panel showed with the server picture.

## Tests

`rustc --edition 2024 --test plugins/hc-halo-account-panel-server-profile/src/logic.rs --crate-name hc_halo_account_panel_server_profile --out-dir target/logic && target/logic/hc_halo_account_panel_server_profile`
