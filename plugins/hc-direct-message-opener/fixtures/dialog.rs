mod hc_direct_message_opener {
    use phoenix_runtime::MountSlot;
    use plugin_harness::{Api, scenario};
    scenario!(dialog_input_and_cancel, |app| {
        app.button(MountSlot::HeaderActions).press();
        let p = app.page();
        assert_eq!(p.title(), "Open Direct Message");
        assert_eq!(p.buttons(), ["Cancel", "Open DM"]);
        p.type_text(0, "<@123456789012345678>");
        p.press(0);
        assert!(app.requests().is_empty());
        app.button(MountSlot::HeaderActions).press();
        let p = app.page();
        p.press(1);
        assert!(app.requests().is_empty());
        p.type_text(0, "<@123456789012345678>");
        p.press(1);
        assert!(
            app.requests()
                .iter()
                .any(|r| matches!(r,Api::Other{path,..} if path=="/users/@me/channels")),
            "{:?} {:?}",
            app.requests(),
            app.toasts()
        );
    });
}
