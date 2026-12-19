# Open DM dialog regression

Run the offline scenario in [dialog.rs](fixtures/dialog.rs) as a plugin-harness integration test. It needs the recording host, a stand-in client and the built plugin. The recorder must walk both the root and the footer in Page::nodes. Put the footer on the traversal stack before the root, so Cancel and Open DM are available in display order. The test host falls back to HeaderActions because it has no title bar.

The scenario enters a mention, cancels, reopens the dialog and submits the empty box. Neither operation should make a request. Entering a valid mention now produces a recorded request for the DM channel. The previous build rejected the same mention because the input node and its event handler used different tags. This test does not contact Discord or send messages.
