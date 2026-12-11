// @name Reveal All Spoilers
// @description Reveals every spoiler in a message from its menu, and can reveal spoilers in new messages as they arrive. Only this device changes.
// @version 0.1.0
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
    label: {
      type: "text",
      title: "Menu row name",
      description: "What the row on the message menu says.",
      default: "Reveal Spoilers",
      onChange: () => addRow(),
    },
    attachments: { type: "switch", title: "Reveal images and files too", description: "Also uncover attachments marked as spoilers, not just spoiler text.", default: true },
    revealNew: {
      type: "switch",
      title: "Reveal new messages",
      description: "Show spoilers uncovered in every message that arrives while Discord is open. Older messages still need the menu row.",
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
    return !!settings.attachments && Array.isArray(message.attachments) && message.attachments.some(isSpoilerAttachment);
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
    if (settings.attachments && Array.isArray(copy.attachments)) copy.attachments = copy.attachments.map(uncoverAttachment);
    return copy;
  }

  let removeRow = null;

  function addRow() {
    if (removeRow) removeRow();
    const label = String(settings.label || "").trim() || "Reveal Spoilers";
    removeRow = phoenix.ui.addMessageAction({
      label,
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
  }

  addRow();

  const created = phoenix.gateway.messageCreate;
  if (created) {
    phoenix.hook(created, {
      before: (message) => (settings.revealNew ? uncover(message) : undefined),
    });
  }
})();
