// @description Reveals every spoiler in a message from its menu, and with Auto reveal on shows new messages with no spoilers at all. Only this device changes.
// @version 0.2.0
// @author DavidHiFi
// @permissions gateway messages

// Ported from Vencord's RevealAllSpoilers. Vencord revealed every spoiler in a
// message on Ctrl-click; Phoenix gives plugins no click on a spoiler, so the
// reveal is a row on the message menu instead. The message is shown again on
// this device with the spoiler marks taken out of its text and its attachments.
// Nothing is sent to Discord, and reloading the channel brings the spoilers back.

(() => {
  "use strict";

  /// Discord's attachment flag for a spoiler.
  const SPOILER_FLAG = 8;
  const SPOILER_TEXT = /\|\|([\s\S]+?)\|\|/g;

  const settings = phoenix.settings.define({
    autoReveal: {
      type: "switch",
      title: "Auto reveal",
      description: "Automatically reveal all spoilers without needing to hold Ctrl. No spoilers at all when enabled.",
      default: false,
    },
  });

  function hasSpoilerText(content) {
    return typeof content === "string" && /\|\|[\s\S]+?\|\|/.test(content);
  }

  function isSpoilerAttachment(attachment) {
    if (!attachment) return false;
    const name = typeof attachment.filename === "string" ? attachment.filename : "";
    return name.startsWith("SPOILER_") || ((attachment.flags | 0) & SPOILER_FLAG) !== 0;
  }

  function hasSpoiler(message) {
    if (!message) return false;
    if (hasSpoilerText(message.content)) return true;
    return Array.isArray(message.attachments) && message.attachments.some(isSpoilerAttachment);
  }

  function uncoverAttachment(attachment) {
    if (!isSpoilerAttachment(attachment)) return attachment;
    const copy = { ...attachment };
    if (typeof copy.filename === "string" && copy.filename.startsWith("SPOILER_")) copy.filename = copy.filename.slice("SPOILER_".length);
    if (typeof copy.flags === "number") copy.flags &= ~SPOILER_FLAG;
    copy.spoiler = false;
    return copy;
  }

  /// The message with its spoilers uncovered, or nothing when it had none.
  function uncover(message) {
    if (!hasSpoiler(message)) return undefined;
    const copy = { ...message };
    if (typeof copy.content === "string") copy.content = copy.content.replace(SPOILER_TEXT, "$1");
    if (Array.isArray(copy.attachments)) copy.attachments = copy.attachments.map(uncoverAttachment);
    return copy;
  }

  phoenix.ui.addMessageAction({
    label: "Reveal Spoilers",
    visible: (ctx) => hasSpoiler(ctx.message),
    onPress: (ctx) => {
      const shown = uncover(ctx.message);
      if (!shown) {
        phoenix.ui.toast("Reveal All Spoilers: no spoilers found in this message");
        return;
      }
      if (!phoenix.messages.updateLocal(shown)) phoenix.ui.toast("Reveal All Spoilers: this Discord build cannot redraw messages");
    },
  });

  const created = phoenix.gateway.messageCreate;
  if (created) {
    phoenix.hook(created, {
      before: (message) => (settings.autoReveal ? uncover(message) : undefined),
    });
  }
})();
