# Account Panel Server Profile (hc-halo-account-panel-server-profile)

AccountPanelServerProfile for Discord Phoenix. In a server where you set a nickname or a server
picture, a one-line panel above your account row shows them. Where you have no server profile it
shows nothing, as HaloCord did. The picture is a setting.

The original let you switch between your account and server profiles from the
account row's right-click menu. The desktop SDK exposes a button on the plugin's
panel, which has a **View Server Profile** action when the panel is visible.
It reads your nickname, pronouns and bio for the current server and shows them
in a read-only dialog. Your server picture is still shown on the panel if
enabled. The regular account row still opens Discord's account profile.

`current_place()` names no server on desktop HaloCord (its `Platform::here` fills only the
channel), so the plugin finds the open server from the channel's row in Phoenix's cache (its key is
`<server id, 20 digits>:<channel id, 20 digits>`).

## HaloCord builds and what is proven

The existing picture panel was seen working on Sunbird 0.8.1 with Discord Phoenix
2.0.100825 on Linux. The desktop SDK has no account-row right-click hook or native
server-profile opener. The button and dialog still need desktop verification.

## Tests

`rustc --edition 2024 --test plugins/hc-halo-account-panel-server-profile/src/logic.rs --crate-name hc_halo_account_panel_server_profile --out-dir target/logic && target/logic/hc_halo_account_panel_server_profile`
